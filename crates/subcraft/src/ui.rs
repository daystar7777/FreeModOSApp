//! SubCraft — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, dark-glass studio aesthetic, 16:9 / 9:16 live kinetic stage
//! preview, integer PCM waveform timeline, and zero-overflow text measurement.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    theme, vk_to_ascii, widgets, FieldIme, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::engine::{SubDocument, MAX_TIMELINE_ZOOM, MIN_TIMELINE_ZOOM};
use crate::layout::{
    self, UiTarget, CUE_PANEL_RECT, INSPECTOR_PANEL_RECT, RIGHT_PANEL_RECT, STAGE_PANEL_RECT,
    STAGE_VIEWPORT_RECT, STATUS_RECT, TIMELINE_RECT, TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    active_word_index, cue_lines_with_word_indices, format_inspector_time, format_ruler_time,
    format_short_time, format_srt_time, format_tenths, waveform_energy_at, AlignMode, AspectMode,
    Cue, FocusField, StylePreset,
};
use crate::semantic;

const PLAYBACK_STEP_MS: u32 = 33;
const PLAYBACK_STEP_NS: u64 = 33_000_000;

fn clock_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn lerp_u8(a: u8, b: u8, num: i32, den: i32) -> u8 {
    if den <= 0 {
        return a;
    }
    let t = num.clamp(0, den);
    let v = (a as i32) + (((b as i32) - (a as i32)) * t) / den;
    v.clamp(0, 255) as u8
}

/// Measure UTF-8 text with `uitk::fonts::text_width` and truncate cleanly with `...`
/// on valid char boundaries so text NEVER overflows or clips its container.
fn fit_text_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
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
    let budget = max_w - ell_w;
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str(ell);
    out
}

/// Wrap explicit lines of `(word_idx, &str)` into visual lines whose measured width
/// stays strictly within `max_w` (truncating any single overlong word cleanly).
fn wrap_stage_words(
    weight: Weight,
    px: u16,
    text: &str,
    max_w: i32,
    max_lines: usize,
) -> Vec<Vec<(usize, String)>> {
    let raw_lines = cue_lines_with_word_indices(text);
    let space_w = fonts::text_width(weight, px, " ").max(3);
    let mut visual: Vec<Vec<(usize, String)>> = Vec::new();

    for line in raw_lines {
        let mut cur_line: Vec<(usize, String)> = Vec::new();
        let mut cur_w = 0i32;

        for (widx, word) in line {
            let safe_word = fit_text_ellipsis(weight, px, word, max_w);
            if safe_word.is_empty() {
                continue;
            }
            let ww = fonts::text_width(weight, px, &safe_word);
            let needed = if cur_line.is_empty() { ww } else { space_w + ww };
            if !cur_line.is_empty() && cur_w + needed > max_w {
                visual.push(cur_line);
                if visual.len() >= max_lines {
                    return visual;
                }
                cur_line = Vec::new();
                cur_w = 0;
            }
            if !cur_line.is_empty() {
                cur_w += space_w;
            }
            cur_w += ww;
            cur_line.push((widx, safe_word));
        }

        if !cur_line.is_empty() {
            visual.push(cur_line);
            if visual.len() >= max_lines {
                return visual;
            }
        }
    }
    visual
}

pub struct App {
    doc: SubDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    ime: FieldIme,
    cue_undo_armed: bool,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    scrubbing: bool,
    next_tick_ns: u64,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let now = syscall::clock_ns();
        let mut doc = SubDocument::new();
        doc.set_clock_ms(now / 1_000_000);
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            ime: FieldIme::default(),
            cue_undo_armed: true,
            hover: None,
            win_drag: None,
            scrubbing: false,
            next_tick_ns: now.saturating_add(PLAYBACK_STEP_NS),
            semantic_hash: 0,
        }
    }

    fn sync_clock(&mut self) -> u64 {
        let ts = clock_ms();
        self.doc.set_clock_ms(ts);
        ts
    }

    fn flush_sem_log(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let _ = self.doc.sem_log.flush_to_os(client, win.wid);
    }

    fn log_shutdown(&mut self, reason: &str) {
        let ts = self.sync_clock();
        self.doc.sem_log.record(
            ts,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.stop",
            "subcraft",
            reason,
        );
    }

    fn flush_ime(&mut self) {
        match self.doc.focus {
            FocusField::CueText => {
                if let Some(cue) = self.doc.cues.get_mut(self.doc.selected_cue) {
                    let before = cue.text.len();
                    self.ime.flush(&mut cue.text);
                    if cue.text.len() != before {
                        self.doc.dirty = true;
                    }
                }
            }
            FocusField::Search => {
                self.ime.flush(&mut self.doc.search_query);
                self.doc.list_scroll = 0;
            }
            FocusField::FilePath => {
                self.ime.flush(&mut self.doc.file_path);
            }
            FocusField::None => {
                let mut sink = String::new();
                self.ime.flush(&mut sink);
            }
        }
        self.cue_undo_armed = true;
    }

    fn set_focus(&mut self, next: FocusField) {
        if self.doc.focus != next {
            self.flush_ime();
            self.doc.focus = next;
            self.cue_undo_armed = true;
        }
    }

    fn reset_playback_timer(&mut self) {
        self.next_tick_ns = syscall::clock_ns().saturating_add(PLAYBACK_STEP_NS);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_ui_click(&mut self, target: UiTarget, px: i32) {
        let ts = self.sync_clock();
        match target {
            UiTarget::CueTextInput => {
                self.set_focus(FocusField::CueText);
                self.doc.status = String::from("Editing cue text (Shift+Enter=newline, Enter=done)");
                self.doc.sem_log.log_human(ts, semantic::NID_CUE_TEXT_INPUT, "focus", "Cue Text", "editing");
                return;
            }
            UiTarget::SearchInput => {
                self.set_focus(FocusField::Search);
                self.doc.status = String::from("Typing search filter...");
                self.doc.sem_log.log_human(ts, semantic::NID_SEARCH_INPUT, "focus", "Search Cues", "editing");
                return;
            }
            UiTarget::PathInput => {
                self.set_focus(FocusField::FilePath);
                self.doc.status = String::from("Editing file path — press Enter to save");
                self.doc.sem_log.log_human(ts, semantic::NID_PATH_INPUT, "focus", "File Path", "editing");
                return;
            }
            _ => {
                self.set_focus(FocusField::None);
            }
        }

        match target {
            UiTarget::NewProj => {
                self.doc.new_blank_project();
                self.doc.sem_log.log_human(ts, semantic::NID_NEW, "click", "New Project", "created");
            }
            UiTarget::SaveProj => {
                if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                }
                self.doc.sem_log.log_human(ts, semantic::NID_SAVE, "click", "Save", &self.doc.file_path.clone());
            }
            UiTarget::LoadProj => {
                if let Err(e) = self.doc.load_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
                self.doc.sem_log.log_human(ts, semantic::NID_LOAD, "click", "Load", &self.doc.file_path.clone());
            }
            UiTarget::ExportSrt => {
                if let Err(e) = self.doc.export_srt_to_fs(&mut self.fs) {
                    self.doc.status = format!("SRT export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, semantic::NID_EXPORT_SRT, "click", "Export SRT", "triggered");
            }
            UiTarget::ExportAss => {
                if let Err(e) = self.doc.export_ass_to_fs(&mut self.fs) {
                    self.doc.status = format!("ASS export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, semantic::NID_EXPORT_ASS, "click", "Export ASS", "triggered");
            }
            UiTarget::ExportVtt => {
                if let Err(e) = self.doc.export_vtt_to_fs(&mut self.fs) {
                    self.doc.status = format!("VTT export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, semantic::NID_EXPORT_VTT, "click", "Export VTT", "triggered");
            }
            UiTarget::ExportFfmpeg => {
                if let Err(e) = self.doc.export_ffmpeg_to_fs(&mut self.fs) {
                    self.doc.status = format!("FFmpeg script failed: {e}");
                }
                self.doc.sem_log.log_human(ts, semantic::NID_EXPORT_FFMPEG, "click", "Export FFmpeg", "triggered");
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc.sem_log.log_human(ts, semantic::NID_UNDO, "click", "Undo", "ok");
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc.sem_log.log_human(ts, semantic::NID_REDO, "click", "Redo", "ok");
            }
            UiTarget::ShiftMinus => {
                self.doc.shift_all(-500);
                self.doc.sem_log.log_human(ts, semantic::NID_SHIFT_MINUS, "click", "Shift", "-500ms");
            }
            UiTarget::ShiftPlus => {
                self.doc.shift_all(500);
                self.doc.sem_log.log_human(ts, semantic::NID_SHIFT_PLUS, "click", "Shift", "+500ms");
            }
            UiTarget::Aspect16x9 => {
                self.doc.set_aspect(AspectMode::Wide16x9);
                self.doc.sem_log.log_human(ts, semantic::NID_ASPECT_16_9, "select", "Aspect", "16:9");
            }
            UiTarget::Aspect9x16 => {
                self.doc.set_aspect(AspectMode::Shorts9x16);
                self.doc.sem_log.log_human(ts, semantic::NID_ASPECT_9_16, "select", "Aspect", "9:16");
            }
            UiTarget::ToggleBox => {
                self.doc.toggle_box();
                self.doc.sem_log.log_human(ts, semantic::NID_TOGGLE_BOX, "toggle", "Backdrop Box", if self.doc.show_box { "on" } else { "off" });
            }
            UiTarget::ToggleKaraoke => {
                self.doc.toggle_karaoke();
                self.doc.sem_log.log_human(ts, semantic::NID_TOGGLE_KARAOKE, "toggle", "Karaoke", if self.doc.karaoke_active { "on" } else { "off" });
            }
            UiTarget::PlayPause | UiTarget::StagePreview => {
                self.doc.toggle_play();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                self.doc.sem_log.log_human(ts, semantic::NID_PLAY_PAUSE, "toggle", "Playback", if self.doc.playing { "play" } else { "pause" });
            }
            UiTarget::ClearSearch => {
                self.doc.clear_search();
                self.doc.sem_log.log_human(ts, semantic::NID_CLEAR_SEARCH, "click", "Clear Search", "ok");
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.doc.sem_log.log_human(ts, semantic::NID_RELOAD_DEMO, "click", "Reload Demo", "ok");
            }
            UiTarget::AddCue => {
                self.doc.add_cue();
                self.doc.sem_log.log_human(ts, semantic::NID_ADD_CUE, "click", "Add Cue", &format!("total={}", self.doc.cues.len()));
            }
            UiTarget::DupCue => {
                self.doc.duplicate_cue();
                self.doc.sem_log.log_human(ts, semantic::NID_DUP_CUE, "click", "Duplicate Cue", &format!("total={}", self.doc.cues.len()));
            }
            UiTarget::DelCue => {
                self.doc.delete_cue();
                self.doc.sem_log.log_human(ts, semantic::NID_DEL_CUE, "click", "Delete Cue", &format!("total={}", self.doc.cues.len()));
            }
            UiTarget::SplitCue => {
                self.doc.split_cue();
                self.doc.sem_log.log_human(ts, semantic::NID_SPLIT_CUE, "click", "Split Cue", &format!("total={}", self.doc.cues.len()));
            }
            UiTarget::MergeCue => {
                self.doc.merge_with_next();
                self.doc.sem_log.log_human(ts, semantic::NID_MERGE_CUE, "click", "Merge Cue", &format!("total={}", self.doc.cues.len()));
            }
            UiTarget::ScrollUp => {
                self.doc.scroll_list(-2);
                self.doc.sem_log.log_human(ts, semantic::NID_SCROLL_UP, "scroll", "Cue List", "up");
            }
            UiTarget::ScrollDown => {
                self.doc.scroll_list(2);
                self.doc.sem_log.log_human(ts, semantic::NID_SCROLL_DOWN, "scroll", "Cue List", "down");
            }
            UiTarget::CueRow(vis_row) => {
                let visible = self.doc.visible_filtered_slice();
                if let Some(&cue_idx) = visible.get(vis_row) {
                    self.doc.select_cue(cue_idx);
                    self.doc.sem_log.log_human(ts, semantic::NID_CUE_ROW_BASE + vis_row as u32, "select", "Cue", &format!("#{}", cue_idx + 1));
                }
            }
            UiTarget::Align(idx) => {
                if let Some(&a) = AlignMode::ALL.get(idx) {
                    self.doc.set_align(a);
                    self.doc.sem_log.log_human(ts, semantic::NID_ALIGN_BASE + idx as u32, "select", "Align", a.label());
                }
            }
            UiTarget::Preset(idx) => {
                let preset = StylePreset::from_index(idx);
                self.doc.set_preset(preset);
                self.doc.sem_log.log_human(ts, semantic::NID_PRESET_BASE + idx as u32, "select", "Preset", preset.spec().short_name);
            }
            UiTarget::StartMinus => {
                self.doc.nudge_start(-100);
                self.doc.sem_log.log_human(ts, semantic::NID_START_MINUS, "adjust", "Cue Start", "-100ms");
            }
            UiTarget::StartPlus => {
                self.doc.nudge_start(100);
                self.doc.sem_log.log_human(ts, semantic::NID_START_PLUS, "adjust", "Cue Start", "+100ms");
            }
            UiTarget::EndMinus => {
                self.doc.nudge_end(-100);
                self.doc.sem_log.log_human(ts, semantic::NID_END_MINUS, "adjust", "Cue End", "-100ms");
            }
            UiTarget::EndPlus => {
                self.doc.nudge_end(100);
                self.doc.sem_log.log_human(ts, semantic::NID_END_PLUS, "adjust", "Cue End", "+100ms");
            }
            UiTarget::SeekStart => {
                self.doc.seek_start();
                self.doc.sem_log.log_human(ts, semantic::NID_SEEK_START, "click", "Seek Start", "0ms");
            }
            UiTarget::PrevCue => {
                self.doc.prev_cue();
                self.doc.sem_log.log_human(ts, semantic::NID_PREV_CUE, "click", "Prev Cue", &format!("#{}", self.doc.selected_cue + 1));
            }
            UiTarget::NextCue => {
                self.doc.next_cue();
                self.doc.sem_log.log_human(ts, semantic::NID_NEXT_CUE, "click", "Next Cue", &format!("#{}", self.doc.selected_cue + 1));
            }
            UiTarget::SeekEnd => {
                self.doc.seek_end();
                self.doc.sem_log.log_human(ts, semantic::NID_SEEK_END, "click", "Seek End", &format!("#{}", self.doc.selected_cue + 1));
            }
            UiTarget::ZoomOut => {
                self.doc.adjust_timeline_zoom(-1);
                self.doc.sem_log.log_human(ts, semantic::NID_ZOOM_OUT, "adjust", "Timeline Zoom", &format!("{}%", self.doc.timeline_zoom * 100));
            }
            UiTarget::ZoomIn => {
                self.doc.adjust_timeline_zoom(1);
                self.doc.sem_log.log_human(ts, semantic::NID_ZOOM_IN, "adjust", "Timeline Zoom", &format!("{}%", self.doc.timeline_zoom * 100));
            }
            UiTarget::TimelineCueBlock(cue_idx) => {
                self.doc.select_cue(cue_idx);
                self.doc.sem_log.log_human(ts, semantic::NID_TIMELINE, "select", "Timeline Cue", &format!("#{}", cue_idx + 1));
            }
            UiTarget::WaveformScrub => {
                let (vs, vd) = self.doc.timeline_window();
                let ms = layout::timeline_x_to_ms(px, vs, vd);
                self.doc.seek_ms(ms);
                self.doc.status = format!("Playhead: {}", format_srt_time(self.doc.playhead_ms));
                self.scrubbing = true;
                self.doc.sem_log.log_human(ts, semantic::NID_TIMELINE, "scrub", "Timeline", &format_srt_time(self.doc.playhead_ms));
            }
            UiTarget::CueTextInput | UiTarget::SearchInput | UiTarget::PathInput => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = self.sync_clock();
        let ctrl = (mods & MOD_CTRL) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        // Global Ctrl shortcuts work even when a textbox has focus
        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        self.flush_ime();
                        let ok = self.doc.undo();
                        if ok {
                            self.doc.sem_log.log_human(ts, semantic::NID_UNDO, "shortcut", "Ctrl+Z", "undo");
                        }
                        return ok;
                    }
                    b'y' => {
                        self.flush_ime();
                        let ok = self.doc.redo();
                        if ok {
                            self.doc.sem_log.log_human(ts, semantic::NID_REDO, "shortcut", "Ctrl+Y", "redo");
                        }
                        return ok;
                    }
                    b's' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        self.doc.sem_log.log_human(ts, semantic::NID_SAVE, "shortcut", "Ctrl+S", &self.doc.file_path.clone());
                        return true;
                    }
                    b'e' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.export_srt_to_fs(&mut self.fs) {
                            self.doc.status = format!("SRT export failed: {e}");
                        }
                        self.doc.sem_log.log_human(ts, semantic::NID_EXPORT_SRT, "shortcut", "Ctrl+E", "export_srt");
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        if vk == VK_TAB {
            let next = match self.doc.focus {
                FocusField::None => FocusField::CueText,
                FocusField::CueText => FocusField::Search,
                FocusField::Search => FocusField::FilePath,
                FocusField::FilePath => FocusField::None,
            };
            self.set_focus(next);
            return true;
        }

        // Focused editable textbox mode (supports Korean/Japanese/English via FieldIme!)
        if self.doc.focus != FocusField::None {
            match vk {
                VK_ESCAPE => {
                    self.set_focus(FocusField::None);
                    return true;
                }
                VK_RETURN => {
                    if self.doc.focus == FocusField::CueText && shift {
                        self.flush_ime();
                        let can_push = self
                            .doc
                            .active_cue()
                            .map(|q| q.text.len() < 180)
                            .unwrap_or(false);
                        if can_push {
                            if self.cue_undo_armed {
                                self.doc.push_undo();
                                self.cue_undo_armed = false;
                            }
                            if let Some(cue) = self.doc.cues.get_mut(self.doc.selected_cue) {
                                cue.text.push('\n');
                            }
                        }
                        return true;
                    }
                    let was_path = self.doc.focus == FocusField::FilePath;
                    self.set_focus(FocusField::None);
                    if was_path {
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                    }
                    return true;
                }
                VK_BACK => {
                    match self.doc.focus {
                        FocusField::CueText => {
                            if self.cue_undo_armed {
                                self.doc.push_undo();
                                self.cue_undo_armed = false;
                            }
                            if let Some(cue) = self.doc.cues.get_mut(self.doc.selected_cue) {
                                self.ime.sync(&mut cue.text, input);
                                self.ime.backspace(&mut cue.text);
                                self.doc.dirty = true;
                            }
                        }
                        FocusField::Search => {
                            self.ime.sync(&mut self.doc.search_query, input);
                            self.ime.backspace(&mut self.doc.search_query);
                            self.doc.list_scroll = 0;
                        }
                        FocusField::FilePath => {
                            self.ime.sync(&mut self.doc.file_path, input);
                            self.ime.backspace(&mut self.doc.file_path);
                        }
                        FocusField::None => {}
                    }
                    return true;
                }
                _ => {
                    let accepted = match self.doc.focus {
                        FocusField::CueText => {
                            let idx = self.doc.selected_cue;
                            if idx < self.doc.cues.len() {
                                let before = self.doc.cues[idx].text.clone();
                                self.ime.sync(&mut self.doc.cues[idx].text, input);
                                let res = self.ime.key(&mut self.doc.cues[idx].text, vk, mods, 200);
                                let ok = res.is_some();
                                if ok {
                                    if self.cue_undo_armed {
                                        let after = core::mem::replace(
                                            &mut self.doc.cues[idx].text,
                                            before,
                                        );
                                        self.doc.push_undo();
                                        self.doc.cues[idx].text = after;
                                        self.cue_undo_armed = false;
                                    }
                                    self.doc.dirty = true;
                                }
                                ok
                            } else {
                                false
                            }
                        }
                        FocusField::Search => {
                            self.ime.sync(&mut self.doc.search_query, input);
                            let ok = self
                                .ime
                                .key(&mut self.doc.search_query, vk, mods, 64)
                                .is_some();
                            if ok {
                                self.doc.list_scroll = 0;
                            }
                            ok
                        }
                        FocusField::FilePath => {
                            self.ime.sync(&mut self.doc.file_path, input);
                            self.ime
                                .key(&mut self.doc.file_path, vk, mods, 96)
                                .is_some()
                        }
                        FocusField::None => false,
                    };
                    if accepted {
                        let (nid, fld) = match self.doc.focus {
                            FocusField::CueText => (semantic::NID_CUE_TEXT_INPUT, "Cue Text"),
                            FocusField::Search => (semantic::NID_SEARCH_INPUT, "Search Cues"),
                            FocusField::FilePath => (semantic::NID_PATH_INPUT, "File Path"),
                            FocusField::None => (NID_APP_CTL, "none"),
                        };
                        self.doc.sem_log.log_human(ts, nid, "edit", fld, "typing");
                    }
                    return accepted;
                }
            }
        }

        // Unfocused navigation & studio hotkeys
        match vk {
            VK_SPACE => {
                self.doc.toggle_play();
                if self.doc.playing {
                    self.reset_playback_timer();
                }
                self.doc.sem_log.log_human(ts, semantic::NID_PLAY_PAUSE, "shortcut", "Space", if self.doc.playing { "play" } else { "pause" });
                return true;
            }
            VK_UP => {
                self.doc.prev_cue();
                self.doc.sem_log.log_human(ts, semantic::NID_PREV_CUE, "shortcut", "Up", &format!("#{}", self.doc.selected_cue + 1));
                return true;
            }
            VK_DOWN => {
                self.doc.next_cue();
                self.doc.sem_log.log_human(ts, semantic::NID_NEXT_CUE, "shortcut", "Down", &format!("#{}", self.doc.selected_cue + 1));
                return true;
            }
            VK_LEFT => {
                self.doc.seek_ms(self.doc.playhead_ms.saturating_sub(500));
                self.doc.sem_log.log_human(ts, semantic::NID_TIMELINE, "shortcut", "Left", "-500ms");
                return true;
            }
            VK_RIGHT => {
                self.doc.seek_ms(self.doc.playhead_ms.saturating_add(500));
                self.doc.sem_log.log_human(ts, semantic::NID_TIMELINE, "shortcut", "Right", "+500ms");
                return true;
            }
            VK_DELETE => {
                self.doc.delete_cue();
                self.doc.sem_log.log_human(ts, semantic::NID_DEL_CUE, "shortcut", "Delete", "cue");
                return true;
            }
            VK_ESCAPE => {
                self.doc.playing = false;
                self.doc.clear_search();
                self.doc.sem_log.log_human(ts, NID_APP_CTL, "shortcut", "Esc", "pause/clear");
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'1' => {
                    self.doc.set_preset(StylePreset::ShortsBoldPop);
                    self.doc.sem_log.log_human(ts, semantic::NID_PRESET_BASE, "shortcut", "Preset 1", "Shorts Pop");
                    return true;
                }
                b'2' => {
                    self.doc.set_preset(StylePreset::NetflixClean);
                    self.doc.sem_log.log_human(ts, semantic::NID_PRESET_BASE + 1, "shortcut", "Preset 2", "Netflix");
                    return true;
                }
                b'3' => {
                    self.doc.set_preset(StylePreset::CinemaYellow);
                    self.doc.sem_log.log_human(ts, semantic::NID_PRESET_BASE + 2, "shortcut", "Preset 3", "Cinema");
                    return true;
                }
                b'4' => {
                    self.doc.set_preset(StylePreset::KaraokeCyan);
                    self.doc.sem_log.log_human(ts, semantic::NID_PRESET_BASE + 3, "shortcut", "Preset 4", "Karaoke");
                    return true;
                }
                b'a' => {
                    let next = if self.doc.aspect == AspectMode::Wide16x9 {
                        AspectMode::Shorts9x16
                    } else {
                        AspectMode::Wide16x9
                    };
                    self.doc.set_aspect(next);
                    self.doc.sem_log.log_human(ts, semantic::NID_ASPECT_16_9, "shortcut", "Aspect", next.label());
                    return true;
                }
                b'k' => {
                    self.doc.toggle_karaoke();
                    self.doc.sem_log.log_human(ts, semantic::NID_TOGGLE_KARAOKE, "shortcut", "Karaoke", if self.doc.karaoke_active { "on" } else { "off" });
                    return true;
                }
                b'b' => {
                    self.doc.toggle_box();
                    self.doc.sem_log.log_human(ts, semantic::NID_TOGGLE_BOX, "shortcut", "Backdrop Box", if self.doc.show_box { "on" } else { "off" });
                    return true;
                }
                b'[' => {
                    self.doc.shift_all(-500);
                    self.doc.sem_log.log_human(ts, semantic::NID_SHIFT_MINUS, "shortcut", "Shift", "-500ms");
                    return true;
                }
                b']' => {
                    self.doc.shift_all(500);
                    self.doc.sem_log.log_human(ts, semantic::NID_SHIFT_PLUS, "shortcut", "Shift", "+500ms");
                    return true;
                }
                b',' => {
                    self.doc.prev_cue();
                    self.doc.sem_log.log_human(ts, semantic::NID_PREV_CUE, "shortcut", "Prev Cue", &format!("#{}", self.doc.selected_cue + 1));
                    return true;
                }
                b'.' => {
                    self.doc.next_cue();
                    self.doc.sem_log.log_human(ts, semantic::NID_NEXT_CUE, "shortcut", "Next Cue", &format!("#{}", self.doc.selected_cue + 1));
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let vis = self.doc.visible_filtered_slice();
        let (vs, vd) = self.doc.timeline_window();
        match layout::hit_ui(x, y, vis.len(), &self.doc.cues, vs, vd) {
            Some(UiTarget::SearchInput | UiTarget::CueTextInput | UiTarget::PathInput) => {
                CURSOR_IBEAM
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

        let title = if self.doc.dirty {
            "SubCraft - Subtitle, Caption & Short-Form Kinetic Text Studio *"
        } else {
            "SubCraft - Subtitle, Caption & Short-Form Kinetic Text Studio"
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
        self.draw_cue_list_panel(&mut surf, p);
        self.draw_right_stage_and_inspector(&mut surf, p);
        self.draw_waveform_timeline(&mut surf, p);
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
        let fitted = fit_text_ellipsis(Weight::Regular, 12, label, rect.width() - 6);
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
        let fitted = fit_text_ellipsis(Weight::Bold, 12, label, rect.width() - 6);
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

        surf.fill_rect(Rect::from_xywh(148, 39, 1, 22), c(p.line));
        self.draw_accent_pill(surf, layout::export_srt_rect(), "SRT", Color::rgb(37, 99, 235), self.hover == Some(UiTarget::ExportSrt), p);
        self.draw_accent_pill(surf, layout::export_ass_rect(), "ASS", Color::rgb(124, 58, 237), self.hover == Some(UiTarget::ExportAss), p);
        self.draw_accent_pill(surf, layout::export_vtt_rect(), "VTT", Color::rgb(13, 148, 136), self.hover == Some(UiTarget::ExportVtt), p);
        self.draw_pill(surf, layout::export_ffmpeg_rect(), "FFmpeg", false, true, self.hover == Some(UiTarget::ExportFfmpeg), p);

        surf.fill_rect(Rect::from_xywh(348, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::undo_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        surf.fill_rect(Rect::from_xywh(454, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::shift_minus_rect(), "-0.5s", false, !self.doc.cues.is_empty(), self.hover == Some(UiTarget::ShiftMinus), p);
        self.draw_pill(surf, layout::shift_plus_rect(), "+0.5s", false, !self.doc.cues.is_empty(), self.hover == Some(UiTarget::ShiftPlus), p);

        surf.fill_rect(Rect::from_xywh(560, 39, 1, 22), c(p.line));
        self.draw_pill(surf, layout::aspect_16_9_rect(), "16:9", self.doc.aspect == AspectMode::Wide16x9, true, self.hover == Some(UiTarget::Aspect16x9), p);
        self.draw_pill(surf, layout::aspect_9_16_rect(), "9:16", self.doc.aspect == AspectMode::Shorts9x16, true, self.hover == Some(UiTarget::Aspect9x16), p);
        self.draw_pill(surf, layout::toggle_box_rect(), "Box", self.doc.show_box, true, self.hover == Some(UiTarget::ToggleBox), p);
        self.draw_pill(surf, layout::toggle_karaoke_rect(), "Karaoke", self.doc.karaoke_active, true, self.hover == Some(UiTarget::ToggleKaraoke), p);

        surf.fill_rect(Rect::from_xywh(774, 39, 1, 22), c(p.line));
        let play_col = if self.doc.playing {
            Color::rgb(225, 29, 72)
        } else {
            Color::rgb(16, 185, 129)
        };
        let play_lbl = if self.doc.playing { "|| Pause" } else { "> Play" };
        self.draw_accent_pill(surf, layout::play_rect(), play_lbl, play_col, self.hover == Some(UiTarget::PlayPause), p);
    }

    fn draw_cue_list_panel(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(CUE_PANEL_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(
                CUE_PANEL_RECT.right - 1,
                CUE_PANEL_RECT.top,
                CUE_PANEL_RECT.right,
                CUE_PANEL_RECT.bottom,
            ),
            c(p.line),
        );

        // Search input box
        let sr = layout::search_input_rect();
        let search_focused = self.doc.focus == FocusField::Search;
        surf.fill_rounded_rect(sr, 4, c(p.inset));
        surf.draw_rounded_outline(sr, 4, if search_focused { c(p.accent) } else { c(p.line) });
        let search_shown = if search_focused {
            format!("{}|", self.ime.shown(&self.doc.search_query))
        } else {
            self.doc.search_query.clone()
        };
        let (stxt, scol) = if search_shown.is_empty() {
            (String::from("Search cues (KR/EN)..."), c(p.muted))
        } else {
            (search_shown, c(p.text))
        };
        let fitted_search = fit_text_ellipsis(Weight::Regular, 12, &stxt, sr.width() - 14);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            sr.left + 7,
            sr.top + (sr.height() - FONT_H) / 2,
            &fitted_search,
            scol,
            sr,
        );

        self.draw_pill(
            surf,
            layout::clear_search_rect(),
            "Clr",
            false,
            !self.doc.search_query.is_empty(),
            self.hover == Some(UiTarget::ClearSearch),
            p,
        );
        self.draw_pill(
            surf,
            layout::reload_demo_rect(),
            "Demo",
            false,
            true,
            self.hover == Some(UiTarget::ReloadDemo),
            p,
        );

        // Cue editing toolbar
        self.draw_pill(surf, layout::add_cue_rect(), "+ Add", false, true, self.hover == Some(UiTarget::AddCue), p);
        self.draw_pill(surf, layout::dup_cue_rect(), "Dup", false, self.doc.active_cue().is_some(), self.hover == Some(UiTarget::DupCue), p);
        self.draw_pill(surf, layout::del_cue_rect(), "Del", false, self.doc.cues.len() > 1, self.hover == Some(UiTarget::DelCue), p);
        let can_split = self.doc.active_cue().map(|q| q.duration_ms() >= 400).unwrap_or(false);
        self.draw_pill(surf, layout::split_cue_rect(), "Split", false, can_split, self.hover == Some(UiTarget::SplitCue), p);
        self.draw_pill(
            surf,
            layout::merge_cue_rect(),
            "Merge",
            false,
            self.doc.selected_cue + 1 < self.doc.cues.len(),
            self.hover == Some(UiTarget::MergeCue),
            p,
        );

        let filtered = self.doc.filtered_indices();
        let count_s = format!("{}/{}", filtered.len(), self.doc.cues.len());
        let cnt_rect = Rect::from_xywh(268, 106, 52, 24);
        let cnt_fit = fit_text_ellipsis(Weight::Bold, 12, &count_s, cnt_rect.width());
        let cw = fonts::text_width(Weight::Bold, 12, &cnt_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            cnt_rect.left + (cnt_rect.width() - cw) / 2,
            cnt_rect.top + (cnt_rect.height() - FONT_H) / 2,
            &cnt_fit,
            c(p.muted),
            cnt_rect,
        );

        let max_scroll = filtered.len().saturating_sub(crate::engine::MAX_VISIBLE_CUE_ROWS);
        self.draw_pill(surf, layout::scroll_up_rect(), "^", false, self.doc.list_scroll > 0, self.hover == Some(UiTarget::ScrollUp), p);
        self.draw_pill(surf, layout::scroll_down_rect(), "v", false, self.doc.list_scroll < max_scroll, self.hover == Some(UiTarget::ScrollDown), p);

        // Table header
        let hdr = layout::cue_header_rect();
        surf.fill_rect(hdr, c(p.bar));
        let hdr_y = hdr.top + (hdr.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 14, hdr_y, "#", c(p.muted), hdr);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 40, hdr_y, "TIME", c(p.muted), hdr);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 134, hdr_y, "SUBTITLE", c(p.muted), hdr);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 336, hdr_y, "CPS", c(p.muted), hdr);

        // Visible cue rows (zero overflow, generous vertical padding)
        let visible = self.doc.visible_filtered_slice();
        if visible.is_empty() {
            let empty_r = Rect::from_xywh(16, 190, 356, 30);
            let msg = fit_text_ellipsis(Weight::Regular, 12, "No matching subtitle cues", empty_r.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                empty_r.left + 8,
                empty_r.top + 7,
                &msg,
                c(p.muted),
                empty_r,
            );
            return;
        }

        for (vis_row, &cue_idx) in visible.iter().enumerate() {
            let cue = &self.doc.cues[cue_idx];
            let r = layout::cue_row_rect(vis_row);
            let is_sel = cue_idx == self.doc.selected_cue;
            let is_hov = self.hover == Some(UiTarget::CueRow(vis_row));
            let is_live = cue.contains_ms(self.doc.playhead_ms);

            let bg = if is_sel {
                c(p.selection)
            } else if is_hov {
                c(p.raised)
            } else {
                c(p.inset)
            };
            let border = if is_sel {
                c(p.accent)
            } else if is_live {
                Color::rgb(56, 189, 248)
            } else {
                c(p.line)
            };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, border);

            if is_sel || is_live {
                let bar_col = if is_sel { Color::rgb(250, 204, 21) } else { Color::rgb(34, 211, 238) };
                surf.fill_rect(Rect::from_xywh(r.left + 1, r.top + 3, 3, r.height() - 6), bar_col);
            }

            let ink_main = if is_sel { c(p.on_selection) } else { c(p.text) };
            let ink_sub = if is_sel { c(p.on_selection) } else { c(p.muted) };
            let ty = r.top + (r.height() - FONT_H) / 2;

            // Index #
            let num_s = format!("{:02}", cue_idx + 1);
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, r.left + 8, ty, &num_s, ink_main, r);

            // Compact timecode `00:06.0-09.4`
            let time_s = format!(
                "{}-{}",
                format_short_time(cue.start_ms),
                format_short_time(cue.end_ms)
            );
            let time_fit = fit_text_ellipsis(Weight::Regular, 12, &time_s, 90);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, r.left + 32, ty, &time_fit, ink_sub, r);

            // Single-line truncated bilingual caption text
            let preview_raw = cue.single_line_preview();
            let text_fit = fit_text_ellipsis(Weight::Regular, 12, &preview_raw, 192);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, r.left + 126, ty, &text_fit, ink_main, r);

            // Color-coded CPS readability pill
            let cps_r = Rect::from_xywh(r.right - 46, r.top + 5, 40, 20);
            let cps_col = c(cue.cps_level().rgb());
            surf.fill_rounded_rect(cps_r, 4, cps_col);
            let cps_s = format_tenths(cue.cps_tenths());
            let cps_fit = fit_text_ellipsis(Weight::Bold, 12, &cps_s, cps_r.width() - 4);
            let cps_w = fonts::text_width(Weight::Bold, 12, &cps_fit);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                cps_r.left + (cps_r.width() - cps_w) / 2,
                cps_r.top + (cps_r.height() - FONT_H) / 2,
                &cps_fit,
                Color::rgb(10, 15, 26),
                cps_r,
            );
        }
    }

    fn draw_right_stage_and_inspector(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rect(RIGHT_PANEL_RECT, c(p.surface));

        // 1. Stage Monitor Panel Header
        surf.fill_rounded_rect(STAGE_PANEL_RECT, 6, c(p.bar));
        surf.draw_rounded_outline(STAGE_PANEL_RECT, 6, c(p.line));

        let hdr_txt = format!(
            "STAGE MONITOR  |  {}  |  {}",
            self.doc.aspect.label(),
            self.doc.preset.spec().name
        );
        let hdr_fit = fit_text_ellipsis(Weight::Bold, 12, &hdr_txt, 330);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            STAGE_PANEL_RECT.left + 8,
            STAGE_PANEL_RECT.top + 3,
            &hdr_fit,
            c(p.accent),
            STAGE_PANEL_RECT,
        );

        for (i, align) in AlignMode::ALL.iter().copied().enumerate() {
            self.draw_pill(
                surf,
                layout::align_btn_rect(i),
                align.short_label(),
                self.doc.align == align,
                true,
                self.hover == Some(UiTarget::Align(i)),
                p,
            );
        }

        // 2. Live Stage Viewport & Cinematic Video Frame
        self.draw_stage_monitor(surf, p);

        // 3. Active Cue Inspector Panel
        surf.fill_rounded_rect(INSPECTOR_PANEL_RECT, 6, c(p.bar));
        surf.draw_rounded_outline(INSPECTOR_PANEL_RECT, 6, c(p.line));

        // Row 1: 4 Subtitle Style Presets
        for (i, preset) in StylePreset::ALL.iter().copied().enumerate() {
            let pr = layout::preset_btn_rect(i);
            let active = self.doc.preset == preset;
            let hovered = self.hover == Some(UiTarget::Preset(i));
            self.draw_pill(surf, pr, preset.spec().short_name, active, true, hovered, p);
            // Tiny color accent dot on left edge of preset button
            let dot = Rect::from_xywh(pr.left + 6, pr.top + 8, 8, 8);
            surf.fill_rounded_rect(dot, 4, c(preset.spec().highlight_bg_rgb));
        }

        // Row 2: Start/End timing nudge controls + CPS Readability Indicator Badge
        let active_cue = self.doc.active_cue();
        let has_cue = active_cue.is_some();
        self.draw_pill(surf, layout::start_minus_rect(), "-.1", false, has_cue, self.hover == Some(UiTarget::StartMinus), p);
        self.draw_pill(surf, layout::start_plus_rect(), "+.1", false, has_cue, self.hover == Some(UiTarget::StartPlus), p);
        self.draw_pill(surf, layout::end_minus_rect(), "-.1", false, has_cue, self.hover == Some(UiTarget::EndMinus), p);
        self.draw_pill(surf, layout::end_plus_rect(), "+.1", false, has_cue, self.hover == Some(UiTarget::EndPlus), p);

        let sv = layout::start_val_rect();
        let ev = layout::end_val_rect();
        surf.fill_rounded_rect(sv, 4, c(p.inset));
        surf.draw_rounded_outline(sv, 4, c(p.line));
        surf.fill_rounded_rect(ev, 4, c(p.inset));
        surf.draw_rounded_outline(ev, 4, c(p.line));

        let (start_s, end_s, cps_text, cps_col) = if let Some(cue) = active_cue {
            let dur_t = (cue.duration_ms() + 50) / 100;
            (
                format_inspector_time(cue.start_ms),
                format_inspector_time(cue.end_ms),
                format!(
                    "{} CPS · {} ({}s)",
                    format_tenths(cue.cps_tenths()),
                    cue.cps_level().badge_label(),
                    format_tenths(dur_t),
                ),
                c(cue.cps_level().rgb()),
            )
        } else {
            (
                String::from("--:--.--"),
                String::from("--:--.--"),
                String::from("No cue selected"),
                c(p.muted),
            )
        };

        let sw = fonts::text_width(Weight::Bold, 12, &start_s);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, sv.left + (sv.width() - sw) / 2, sv.top + 4, &start_s, c(p.text), sv);
        let ew = fonts::text_width(Weight::Bold, 12, &end_s);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, ev.left + (ev.width() - ew) / 2, ev.top + 4, &end_s, c(p.text), ev);

        let cr = layout::cps_badge_rect();
        surf.fill_rounded_rect(cr, 4, c(p.inset));
        surf.draw_rounded_outline(cr, 4, cps_col);
        surf.fill_rounded_rect(Rect::from_xywh(cr.left + 6, cr.top + 7, 10, 10), 5, cps_col);
        let cps_fit = fit_text_ellipsis(Weight::Bold, 12, &cps_text, cr.width() - 24);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            cr.left + 21,
            cr.top + (cr.height() - FONT_H) / 2,
            &cps_fit,
            cps_col,
            cr,
        );

        // Row 3: Editable Cue Text Box (2-line display, IME-capable)
        let cue_lbl = format!("CUE#{:02}", self.doc.selected_cue + 1);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            398,
            356,
            &cue_lbl,
            c(p.accent),
            INSPECTOR_PANEL_RECT,
        );

        let tr = layout::cue_text_input_rect();
        let text_focused = self.doc.focus == FocusField::CueText;
        surf.fill_rounded_rect(tr, 4, c(p.inset));
        surf.draw_rounded_outline(tr, 4, if text_focused { c(p.accent) } else { c(p.line) });

        let raw_cue_text = active_cue.map(|q| q.text.as_str()).unwrap_or("");
        let shown_text = if text_focused {
            format!("{}|", self.ime.shown(raw_cue_text))
        } else {
            String::from(raw_cue_text)
        };
        let mut lines = shown_text.split('\n');
        let l1 = lines.next().unwrap_or("");
        let l2 = lines.next().unwrap_or("");
        let l1_fit = fit_text_ellipsis(Weight::Regular, 14, l1, tr.width() - 16);
        let l2_fit = fit_text_ellipsis(Weight::Regular, 14, l2, tr.width() - 16);
        fonts::draw_text(surf, &self.font, Weight::Regular, 14, tr.left + 8, tr.top + 4, &l1_fit, c(p.text), tr);
        if !l2_fit.is_empty() {
            fonts::draw_text(surf, &self.font, Weight::Regular, 14, tr.left + 8, tr.top + 24, &l2_fit, c(p.muted), tr);
        }

        // Row 4: Editable File Path Box
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            398,
            397,
            "FILE",
            c(p.muted),
            INSPECTOR_PANEL_RECT,
        );
        let pr = layout::path_input_rect();
        let path_focused = self.doc.focus == FocusField::FilePath;
        surf.fill_rounded_rect(pr, 4, c(p.inset));
        surf.draw_rounded_outline(pr, 4, if path_focused { c(p.accent) } else { c(p.line) });
        let path_shown = if path_focused {
            format!("{}|", self.ime.shown(&self.doc.file_path))
        } else {
            self.doc.file_path.clone()
        };
        let path_fit = fit_text_ellipsis(Weight::Regular, 12, &path_shown, pr.width() - 14);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            pr.left + 7,
            pr.top + (pr.height() - FONT_H) / 2,
            &path_fit,
            c(p.text),
            pr,
        );
    }

    fn draw_stage_monitor(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let vp = STAGE_VIEWPORT_RECT;
        surf.fill_rounded_rect(vp, 5, Color::rgb(9, 13, 22));
        surf.draw_rounded_outline(vp, 5, c(p.line));

        // Left & right studio matte telemetry
        let (rw, rh) = self.doc.aspect.resolution();
        let res_s = format!("{rw}x{rh}");
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, vp.left + 8, vp.top + 8, &res_s, Color::rgb(100, 116, 139), vp);
        let mode_s = if self.doc.aspect == AspectMode::Shorts9x16 { "SHORTS" } else { "WIDE HD" };
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, vp.left + 8, vp.top + 24, mode_s, Color::rgb(71, 85, 105), vp);

        let status_dot = if self.doc.playing { Color::rgb(244, 63, 94) } else { Color::rgb(56, 189, 248) };
        let play_s = if self.doc.playing { "PLAY" } else { "PAUSED" };
        let pw = fonts::text_width(Weight::Bold, 12, play_s);
        surf.fill_rounded_rect(Rect::from_xywh(vp.right - pw - 20, vp.top + 12, 7, 7), 3, status_dot);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, vp.right - pw - 8, vp.top + 8, play_s, status_dot, vp);

        if let Some(cue) = self.doc.active_cue() {
            let spk = fit_text_ellipsis(Weight::Regular, 12, &cue.speaker, 76);
            let sw = fonts::text_width(Weight::Regular, 12, &spk);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, vp.right - sw - 8, vp.bottom - 20, &spk, Color::rgb(148, 163, 184), vp);
        }

        // Aspect-locked cinematic video frame (`16:9` or `9:16`)
        let frame = layout::stage_frame_rect(self.doc.aspect);
        self.draw_cinematic_backdrop(surf, frame);

        // Safe-title corner guide brackets
        let guide = Color::rgb(71, 85, 105);
        let m = 8;
        let gl = 7;
        surf.fill_rect(Rect::from_xywh(frame.left + m, frame.top + m, gl, 1), guide);
        surf.fill_rect(Rect::from_xywh(frame.left + m, frame.top + m, 1, gl), guide);
        surf.fill_rect(Rect::from_xywh(frame.right - m - gl, frame.top + m, gl, 1), guide);
        surf.fill_rect(Rect::from_xywh(frame.right - m - 1, frame.top + m, 1, gl), guide);
        surf.fill_rect(Rect::from_xywh(frame.left + m, frame.bottom - m - 1, gl, 1), guide);
        surf.fill_rect(Rect::from_xywh(frame.left + m, frame.bottom - m - gl, 1, gl), guide);
        surf.fill_rect(Rect::from_xywh(frame.right - m - gl, frame.bottom - m - 1, gl, 1), guide);
        surf.fill_rect(Rect::from_xywh(frame.right - m - 1, frame.bottom - m - gl, 1, gl), guide);

        // Shorts phone bezel details when in 9:16 mode
        if self.doc.aspect == AspectMode::Shorts9x16 {
            surf.draw_rounded_outline(frame, 8, Color::rgb(100, 116, 139));
            let notch = Rect::from_xywh(frame.left + (frame.width() - 24) / 2, frame.top + 3, 24, 3);
            surf.fill_rounded_rect(notch, 1, Color::rgb(15, 23, 42));
            // Subtle Shorts right-rail overlay hint dots
            for k in 0..3 {
                let d = Rect::from_xywh(frame.right - 10, frame.bottom - 52 + k * 14, 6, 6);
                surf.fill_rect_alpha(d, Color::rgb(226, 232, 240), 75);
            }
        } else {
            surf.draw_rect_outline(frame, Color::rgb(71, 85, 105), 1);
        }

        // Render active subtitle cue with outline, drop shadow, backdrop box & karaoke highlight
        let live_cue = self
            .doc
            .cue_at_playhead()
            .map(|(_, q)| q)
            .or_else(|| self.doc.active_cue());
        if let Some(cue) = live_cue {
            self.draw_stage_subtitle(surf, frame, cue);
        }
    }

    fn draw_cinematic_backdrop(&self, surf: &mut SurfaceMut<'_>, frame: Rect) {
        let fh = frame.height().max(1);
        let phase = ((self.doc.playhead_ms / 60) % 240) as i32;
        let pulse = if phase < 120 { phase } else { 240 - phase }; // 0..120 integer triangle wave

        let top_c = Color::rgb(14, 24, 48);
        let mid_c = Color::rgb(
            (28 + pulse / 10) as u8,
            (44 + pulse / 12) as u8,
            (84 + pulse / 6) as u8,
        );
        let bot_c = Color::rgb(10, 15, 28);

        let mid_y = fh / 2;
        for dy in 0..fh {
            let col = if dy < mid_y {
                Color::rgb(
                    lerp_u8(top_c.r, mid_c.r, dy, mid_y.max(1)),
                    lerp_u8(top_c.g, mid_c.g, dy, mid_y.max(1)),
                    lerp_u8(top_c.b, mid_c.b, dy, mid_y.max(1)),
                )
            } else {
                let rem = (fh - mid_y).max(1);
                let d2 = dy - mid_y;
                Color::rgb(
                    lerp_u8(mid_c.r, bot_c.r, d2, rem),
                    lerp_u8(mid_c.g, bot_c.g, d2, rem),
                    lerp_u8(mid_c.b, bot_c.b, d2, rem),
                )
            };
            surf.fill_rect(Rect::from_xywh(frame.left, frame.top + dy, frame.width(), 1), col);
        }

        // Subtle atmospheric light streak across cinematic horizon
        let glow_y = frame.top + (fh * 42) / 100;
        let glow_x = frame.left + ((frame.width() * (20 + pulse / 2)) / 120);
        let glow_r = Rect::from_xywh(glow_x - 36, glow_y - 12, 72, 24).intersect(frame);
        surf.fill_rect_alpha(glow_r, Color::rgb(56, 189, 248), 32);
        let glow_r2 = Rect::from_xywh(frame.left + 8, glow_y + 2, frame.width() - 16, 2).intersect(frame);
        surf.fill_rect_alpha(glow_r2, Color::rgb(129, 140, 248), 40);
    }

    fn draw_stage_subtitle(&self, surf: &mut SurfaceMut<'_>, frame: Rect, cue: &Cue) {
        let spec = self.doc.preset.spec();
        let weight = if spec.bold { Weight::Bold } else { Weight::Regular };
        let px = if self.doc.aspect == AspectMode::Shorts9x16 {
            12
        } else {
            spec.preview_px
        };
        let pad_x = if self.doc.aspect == AspectMode::Shorts9x16 { 8 } else { 18 };
        let max_w = (frame.width() - pad_x * 2).max(20);
        let max_lines = if self.doc.aspect == AspectMode::Shorts9x16 { 4 } else { 3 };

        let lines = wrap_stage_words(weight, px, &cue.text, max_w, max_lines);
        if lines.is_empty() {
            return;
        }

        let space_w = fonts::text_width(weight, px, " ").max(4);
        let line_step = if px >= 16 { 22 } else { 18 };
        let box_pad_y = 5;
        let block_h = (lines.len() as i32) * line_step + box_pad_y * 2;

        let block_top = match self.doc.align {
            AlignMode::Top => frame.top + 14,
            AlignMode::Center => frame.top + (frame.height() - block_h) / 2,
            AlignMode::Bottom => (frame.bottom - block_h - 12).max(frame.top + 8),
        };

        // Measure each visual line width
        let mut line_widths: Vec<i32> = Vec::with_capacity(lines.len());
        let mut widest = 0i32;
        for line in &lines {
            let mut lw = 0i32;
            for (wi, (_, word)) in line.iter().enumerate() {
                if wi > 0 {
                    lw += space_w;
                }
                lw += fonts::text_width(weight, px, word);
            }
            if lw > widest {
                widest = lw;
            }
            line_widths.push(lw);
        }

        // Translucent dark-glass subtitle backdrop box
        if self.doc.show_box {
            let bx_w = (widest + 16).min(frame.width() - 8);
            let bx_x = frame.left + (frame.width() - bx_w) / 2;
            let box_rect = Rect::from_xywh(bx_x, block_top, bx_w, block_h).intersect(frame);
            surf.fill_rect_alpha(box_rect, c(spec.box_rgb), spec.box_alpha);
            surf.draw_rect_outline(box_rect, Color::rgb(51, 65, 85), 1);
        }

        let active_w = if self.doc.karaoke_active {
            active_word_index(cue, self.doc.playhead_ms)
        } else {
            None
        };

        let outline_col = c(spec.outline_rgb);
        let shadow_col = c(spec.shadow_rgb);
        let primary_col = c(spec.primary_rgb);
        let hi_fg = c(spec.highlight_rgb);
        let hi_bg = c(spec.highlight_bg_rgb);

        for (li, line) in lines.iter().enumerate() {
            let lw = line_widths[li];
            let mut wx = frame.left + (frame.width() - lw) / 2;
            let row_y = block_top + box_pad_y + (li as i32) * line_step;
            let cell_top = row_y + (line_step - FONT_H) / 2;

            for (wi, (gidx, word)) in line.iter().enumerate() {
                if wi > 0 {
                    wx += space_w;
                }
                let ww = fonts::text_width(weight, px, word);
                let is_hi = active_w == Some(*gidx);

                if is_hi {
                    let pill = Rect::from_xywh(wx - 3, row_y + 1, ww + 6, line_step - 2)
                        .intersect(frame);
                    surf.fill_rounded_rect(pill, 4, hi_bg);
                    fonts::draw_text(surf, &self.font, weight, px, wx, cell_top, word, hi_fg, frame);
                } else {
                    // Drop shadow
                    if spec.shadow_px > 0 {
                        fonts::draw_text(
                            surf,
                            &self.font,
                            weight,
                            px,
                            wx + spec.shadow_px,
                            cell_top + spec.shadow_px,
                            word,
                            shadow_col,
                            frame,
                        );
                    }
                    // Outline stroke
                    let o = spec.outline_px.clamp(1, 2);
                    for (dx, dy) in [(-o, 0), (o, 0), (0, -o), (0, o)] {
                        fonts::draw_text(
                            surf,
                            &self.font,
                            weight,
                            px,
                            wx + dx,
                            cell_top + dy,
                            word,
                            outline_col,
                            frame,
                        );
                    }
                    // Crisp foreground text
                    fonts::draw_text(
                        surf,
                        &self.font,
                        weight,
                        px,
                        wx,
                        cell_top,
                        word,
                        primary_col,
                        frame,
                    );
                }
                wx += ww;
            }
        }
    }

    fn draw_waveform_timeline(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
    ) {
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

        // Header strip: Playhead timecode pill + transport + zoom + PCM label
        let tc_r = layout::timecode_pill_rect();
        surf.fill_rounded_rect(tc_r, 4, c(p.inset));
        surf.draw_rounded_outline(tc_r, 4, c(p.accent));
        let tc_s = format!(
            "{} / {}",
            format_srt_time(self.doc.playhead_ms),
            format_ruler_time(self.doc.total_duration_ms())
        );
        let tc_fit = fit_text_ellipsis(Weight::Bold, 12, &tc_s, tc_r.width() - 10);
        let tcw = fonts::text_width(Weight::Bold, 12, &tc_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            tc_r.left + (tc_r.width() - tcw) / 2,
            tc_r.top + (tc_r.height() - FONT_H) / 2,
            &tc_fit,
            Color::rgb(56, 189, 248),
            tc_r,
        );

        self.draw_pill(surf, layout::seek_start_rect(), "|<", false, true, self.hover == Some(UiTarget::SeekStart), p);
        self.draw_pill(surf, layout::prev_cue_rect(), "<", false, self.doc.selected_cue > 0, self.hover == Some(UiTarget::PrevCue), p);
        self.draw_pill(surf, layout::next_cue_rect(), ">", false, self.doc.selected_cue + 1 < self.doc.cues.len(), self.hover == Some(UiTarget::NextCue), p);
        self.draw_pill(surf, layout::seek_end_rect(), ">|", false, !self.doc.cues.is_empty(), self.hover == Some(UiTarget::SeekEnd), p);

        self.draw_pill(surf, layout::zoom_out_rect(), "Z-", false, self.doc.timeline_zoom > MIN_TIMELINE_ZOOM, self.hover == Some(UiTarget::ZoomOut), p);
        let zoom_s = format!("{}%", self.doc.timeline_zoom * 100);
        let zlbl_r = layout::zoom_label_rect();
        let zw = fonts::text_width(Weight::Bold, 12, &zoom_s);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            zlbl_r.left + (zlbl_r.width() - zw) / 2,
            zlbl_r.top + (zlbl_r.height() - FONT_H) / 2,
            &zoom_s,
            c(p.text),
            zlbl_r,
        );
        self.draw_pill(surf, layout::zoom_in_rect(), "Z+", false, self.doc.timeline_zoom < MAX_TIMELINE_ZOOM, self.hover == Some(UiTarget::ZoomIn), p);

        let pcm_s = format!(
            "AUDIO WAVEFORM (PCM 48kHz)  ·  {} cues  ·  Click/drag waveform to scrub",
            self.doc.cues.len()
        );
        let pcm_r = Rect::from_xywh(474, 428, 396, 22);
        let pcm_fit = fit_text_ellipsis(Weight::Regular, 12, &pcm_s, pcm_r.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            pcm_r.left,
            pcm_r.top + (pcm_r.height() - FONT_H) / 2,
            &pcm_fit,
            c(p.muted),
            pcm_r,
        );

        let (view_start, view_dur) = self.doc.timeline_window();
        let view_end = view_start.saturating_add(view_dur);

        // Time ruler ticks
        let ruler = layout::ruler_rect();
        surf.fill_rect(ruler, c(p.inset));
        let tick_step_ms = if view_dur <= 10_000 {
            1_000
        } else if view_dur <= 20_000 {
            2_000
        } else {
            4_000
        };
        let first_tick = ((view_start + tick_step_ms - 1) / tick_step_ms) * tick_step_ms;
        let mut t = first_tick;
        while t <= view_end {
            let tx = layout::timeline_ms_to_x(t, view_start, view_dur);
            if tx >= ruler.left && tx < ruler.right {
                surf.fill_rect(Rect::from_xywh(tx, ruler.bottom - 5, 1, 5), c(p.line));
                let ts = format_ruler_time(t);
                let tw = fonts::text_width(Weight::Regular, 12, &ts);
                if tx + tw + 4 < ruler.right {
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Regular,
                        12,
                        tx + 3,
                        ruler.top - 1,
                        &ts,
                        c(p.muted),
                        ruler,
                    );
                }
            }
            t = t.saturating_add(tick_step_ms);
        }

        // Procedural Integer PCM Audio Waveform Bars
        let wf = layout::waveform_rect();
        surf.fill_rect(wf, Color::rgb(11, 17, 29));
        surf.draw_rect_outline(wf, c(p.line), 1);

        let mid_y = wf.top + wf.height() / 2;
        surf.fill_rect(Rect::from_xywh(wf.left + 1, mid_y, wf.width() - 2, 1), Color::rgb(30, 41, 59));

        let bar_pitch = 5;
        let bar_w = 3;
        let max_half = (wf.height() / 2) - 3;
        let mut bx = wf.left + 2;
        while bx + bar_w < wf.right - 1 {
            let ms = layout::timeline_x_to_ms(bx + 1, view_start, view_dur);
            let (energy, cue_opt) = waveform_energy_at(ms, &self.doc.cues);
            let half_h = (((energy as i32) * max_half) / 100).max(2);
            let bar_col = match cue_opt {
                Some(idx) if idx == self.doc.selected_cue => Color::rgb(250, 204, 21),
                Some(_) => Color::rgb(45, 212, 191),
                None => Color::rgb(51, 65, 85),
            };
            surf.fill_rect(
                Rect::from_xywh(bx, mid_y - half_h, bar_w, half_h * 2 + 1),
                bar_col,
            );
            bx += bar_pitch;
        }

        // Synchronized Cue Blocks Track
        let lane = layout::cue_track_rect();
        surf.fill_rect(lane, c(p.inset));
        surf.draw_rect_outline(lane, c(p.line), 1);

        for (idx, cue) in self.doc.cues.iter().enumerate() {
            let Some(br) = layout::cue_block_rect(cue, view_start, view_dur) else {
                continue;
            };
            let is_sel = idx == self.doc.selected_cue;
            let is_hov = self.hover == Some(UiTarget::TimelineCueBlock(idx));
            let bg = if is_sel {
                Color::rgb(2, 132, 199)
            } else if is_hov {
                Color::rgb(51, 65, 85)
            } else {
                Color::rgb(30, 58, 95)
            };
            let border = if is_sel {
                Color::rgb(250, 204, 21)
            } else {
                Color::rgb(71, 85, 105)
            };
            surf.fill_rounded_rect(br, 3, bg);
            surf.draw_rounded_outline(br, 3, border);

            if br.width() >= 26 {
                let raw_lbl = format!("#{} {}", idx + 1, cue.single_line_preview());
                let lbl = fit_text_ellipsis(Weight::Regular, 12, &raw_lbl, br.width() - 8);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    br.left + 4,
                    br.top + (br.height() - FONT_H) / 2,
                    &lbl,
                    Color::rgb(248, 250, 252),
                    br,
                );
            }
        }

        // Playhead Needle across ruler + waveform + cue lane
        if self.doc.playhead_ms >= view_start && self.doc.playhead_ms <= view_end {
            let px = layout::timeline_ms_to_x(self.doc.playhead_ms, view_start, view_dur)
                .clamp(wf.left, wf.right - 2);
            let needle = Color::rgb(244, 63, 94);
            surf.fill_rounded_rect(Rect::from_xywh(px - 4, ruler.top + 1, 10, 10), 3, needle);
            surf.fill_rect(Rect::from_xywh(px, ruler.top + 9, 2, lane.bottom - ruler.top - 9), needle);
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
        let line = format!(
            "Cue #{}/{}  |  {}  |  {} {}  |  {}",
            self.doc.selected_cue + 1,
            self.doc.cues.len(),
            format_srt_time(self.doc.playhead_ms),
            self.doc.aspect.label(),
            self.doc.preset.spec().short_name,
            self.doc.status
        );
        let fitted = fit_text_ellipsis(Weight::Regular, 12, &line, STATUS_RECT.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + (STATUS_RECT.height() - FONT_H) / 2,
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
        "SubCraft",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees minimal bare-metal 64 KiB user stack usage
    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    app.flush_sem_log(&mut client, &win);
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
                    app.log_shutdown("close_request");
                    app.flush_sem_log(&mut client, &win);
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                        app.scrubbing = false;
                    }
                    redraw = true;
                    user_interaction = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_shutdown("alt_f4");
                        app.flush_sem_log(&mut client, &win);
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        app.flush_sem_log(&mut client, &win);
                        redraw = true;
                        user_interaction = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let ts = app.sync_clock();
                    let was_playing = app.doc.playing;
                    app.flush_ime();
                    let tree_snap = semantic::build_semantic_tree(&app.doc);
                    let act_id = act.act_id;
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("subcraft"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        ts,
                        Some(&tree_snap),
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
                    app.flush_sem_log(&mut client, &win);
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
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_shutdown("close_button");
                                app.flush_sem_log(&mut client, &win);
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let vis = app.doc.visible_filtered_slice();
                            let (vs, vd) = app.doc.timeline_window();
                            if let Some(target) =
                                layout::hit_ui(p.x, p.y, vis.len(), &app.doc.cues, vs, vd)
                            {
                                app.handle_ui_click(target, p.x);
                                app.flush_sem_log(&mut client, &win);
                                redraw = true;
                                user_interaction = true;
                            } else {
                                app.set_focus(FocusField::None);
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
                        } else if app.scrubbing {
                            let (vs, vd) = app.doc.timeline_window();
                            let ms = layout::timeline_x_to_ms(p.x, vs, vd);
                            if ms != app.doc.playhead_ms {
                                app.doc.seek_ms(ms);
                                redraw = true;
                            }
                        } else {
                            let vis = app.doc.visible_filtered_slice();
                            let (vs, vd) = app.doc.timeline_window();
                            let nh = layout::hit_ui(p.x, p.y, vis.len(), &app.doc.cues, vs, vd);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        if app.scrubbing {
                            app.scrubbing = false;
                            let ts = app.sync_clock();
                            app.doc.sem_log.log_human(
                                ts,
                                semantic::NID_TIMELINE,
                                "scrub_end",
                                "Timeline",
                                &format_srt_time(app.doc.playhead_ms),
                            );
                            app.flush_sem_log(&mut client, &win);
                            user_interaction = true;
                            redraw = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        let ts = app.sync_clock();
                        if CUE_PANEL_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.scroll_list(-1);
                                app.doc.sem_log.log_human(ts, semantic::NID_CUE_LIST, "scroll", "Cue List", "wheel_up");
                                app.flush_sem_log(&mut client, &win);
                                redraw = true;
                                user_interaction = true;
                            } else if p.wheel < 0 {
                                app.doc.scroll_list(1);
                                app.doc.sem_log.log_human(ts, semantic::NID_CUE_LIST, "scroll", "Cue List", "wheel_down");
                                app.flush_sem_log(&mut client, &win);
                                redraw = true;
                                user_interaction = true;
                            }
                        } else if TIMELINE_RECT.contains_point(p.x, p.y) {
                            if p.wheel > 0 {
                                app.doc.adjust_timeline_zoom(1);
                                app.doc.sem_log.log_human(ts, semantic::NID_ZOOM_SLIDER, "adjust", "Timeline Zoom", &format!("{}%", app.doc.timeline_zoom * 100));
                                app.flush_sem_log(&mut client, &win);
                                redraw = true;
                                user_interaction = true;
                            } else if p.wheel < 0 {
                                app.doc.adjust_timeline_zoom(-1);
                                app.doc.sem_log.log_human(ts, semantic::NID_ZOOM_SLIDER, "adjust", "Timeline Zoom", &format!("{}%", app.doc.timeline_zoom * 100));
                                app.flush_sem_log(&mut client, &win);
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

        if app.doc.playing {
            let now = syscall::clock_ns();
            if now >= app.next_tick_ns {
                if app.doc.step_playback(PLAYBACK_STEP_MS) {
                    redraw = true;
                }
                app.next_tick_ns = now.saturating_add(PLAYBACK_STEP_NS);
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, user_interaction);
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
            let remain = app.next_tick_ns.saturating_sub(now).max(2_000_000);
            client.wait_next(&[], remain).map(|_| ())
        } else {
            client.wait_forever()
        };
        if wait_res.is_err() {
            return 0;
        }
    }
}
