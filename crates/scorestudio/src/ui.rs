//! ScoreStudio — Native FreeModOS `uitk` bare-metal music notation, piano/fretboard
//! theory & MIDI composition studio renderer and event loop.
//!
//! - Pure integer (`#![deny(clippy::float_arithmetic)]`)
//! - Heap-boxed `App` for 64 KiB bare-metal stack safety
//! - Dark-glass studio chrome (`desktop_theme().palette()`) + crisp sheet-music parchment
//! - Guaranteed ZERO text overflow/clipping via `uitk::fonts::text_width` truncation

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, KEY_FLAG_DOWN, MK_LBUTTON, MK_RBUTTON, MOD_CTRL,
    POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK, VK_DELETE, VK_DOWN, VK_LEFT,
    VK_RIGHT, VK_SPACE, VK_UP, WS_VISIBLE,
};

use crate::audio::OptionalAudioOut;
use crate::layout::{
    self, UiTarget, BLACK_KEY_H, CIRCLE_CARD_RECT, CIRCLE_CX, CIRCLE_CY, CIRCLE_R_IN,
    CIRCLE_R_OUT, FRET_BOARD_RECT, FRET_CARD_RECT, FRET_COL_W, FRET_NUT_W, FRET_ROW_H,
    PIANO_BED_RECT, PIANO_CARD_RECT, STAFF_BAR_W, STAFF_BOT_LINE_Y, STAFF_CARD_RECT, STAFF_GRID_X,
    STAFF_LINE_SP, STAFF_PAPER_RECT, STAFF_STEP_W, STAFF_TOP_LINE_Y, STATUS_RECT, THEORY_BAR_RECT,
    THEORY_INFO_RECT, TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    EntryTool, NoteDuration, ProgressionPreset, ScoreDoc, BEATS_PER_BAR, DEFAULT_JSON_PATH,
    DEFAULT_MIDI_PATH, DEFAULT_PDF_PATH, DEFAULT_WAV_PATH, NUM_BARS, NUM_STEPS,
};
use crate::semantic::{
    self, NID_APPEND_NOTE, NID_APP_CTL, NID_BAR_BASE, NID_BPM_DOWN, NID_BPM_UP, NID_CLEAR_STEP,
    NID_CYCLE_CHORD, NID_DUR_BASE, NID_EXPORT_MID, NID_EXPORT_PDF, NID_EXPORT_WAV, NID_FRETBOARD,
    NID_IMPORT_MID, NID_KEY_BASE, NID_LOAD_JSON, NID_PIANO_BASE, NID_PLAY_PAUSE, NID_PROG_BASE,
    NID_REDO, NID_RELOAD_DEMO, NID_SAVE_JSON, NID_SCALE_BASE, NID_STAFF, NID_STEP_NEXT,
    NID_STEP_PREV, NID_TRANSPOSE_DOWN, NID_TRANSPOSE_UP, NID_UNDO,
};
use crate::synth::{midi_to_hz_rounded, render_note_preview, SAMPLE_RATE};
use crate::theory::{
    chord_guitar_voicing_low_to_high, circle_offset, diatonic_pos_and_accidental,
    fifths_slot_for_pc, format_voicing_tab, guitar_midi, is_in_scale, is_voicing_dot, key_name,
    key_sig_accidentals, midi_note_name, pc_name, scale_notes_string, ChordSpec, ScaleKind,
    FIFTHS_MAJ_LABELS, FIFTHS_MIN_LABELS, FIFTHS_ORDER, FLAT_SIG_POS, GUITAR_MAX_FRET,
    GUITAR_STRING_LABELS, MAX_MIDI, MIN_MIDI, SHARP_SIG_POS,
};

// Refined studio accents & sheet-music parchment colors
const PAPER_BG: Color = Color::rgb(250, 246, 236);
const PAPER_ALT: Color = Color::rgb(244, 239, 226);
const PAPER_BORDER: Color = Color::rgb(176, 166, 146);
const INK_DARK: Color = Color::rgb(22, 28, 42);
const INK_STAFF: Color = Color::rgb(68, 76, 92);
const INK_CHORD: Color = Color::rgb(29, 78, 216);
const INK_ACTIVE: Color = Color::rgb(14, 116, 144);

const GOLD: Color = Color::rgb(245, 185, 42);
const GOLD_DARK: Color = Color::rgb(168, 116, 14);
const EMERALD: Color = Color::rgb(46, 204, 138);
const SKY: Color = Color::rgb(56, 189, 248);
const CYAN_GLOW: Color = Color::rgb(34, 211, 238);
const INDIGO: Color = Color::rgb(99, 102, 241);
const ROSE: Color = Color::rgb(244, 114, 138);

const FRET_WOOD: Color = Color::rgb(42, 29, 22);
const FRET_WOOD_DARK: Color = Color::rgb(32, 21, 16);
const FRET_NUT: Color = Color::rgb(236, 228, 210);
const FRET_WIRE: Color = Color::rgb(164, 158, 148);
const FRET_INLAY: Color = Color::rgb(194, 186, 170);

#[inline]
fn now_ms() -> u64 {
    syscall::clock_ns() / 1_000_000
}

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn mix_color(a: Color, b: Color, b_pct: u32) -> Color {
    let bp = b_pct.min(100);
    let ap = 100 - bp;
    Color::rgb(
        ((a.r as u32 * ap + b.r as u32 * bp) / 100) as u8,
        ((a.g as u32 * ap + b.g as u32 * bp) / 100) as u8,
        ((a.b as u32 * ap + b.b as u32 * bp) / 100) as u8,
    )
}

/// Truncate `text` cleanly so `uitk::fonts::text_width(weight, px, out) <= max_w`.
fn truncate_fit(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let dots = "..";
    let dots_w = fonts::text_width(weight, px, dots);
    if dots_w >= max_w {
        return String::new();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let prev = out.len();
        out.push(ch);
        if fonts::text_width(weight, px, &out) + dots_w > max_w {
            out.truncate(prev);
            break;
        }
    }
    out.push_str(dots);
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_text_fit(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    x: i32,
    y: i32,
    max_w: i32,
    text: &str,
    color: Color,
    clip: Rect,
) {
    let fitted = truncate_fit(weight, px, text, max_w);
    if !fitted.is_empty() {
        fonts::draw_text(surf, font, weight, px, x, y, &fitted, color, clip);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_center_fit(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    text: &str,
    color: Color,
) {
    let max_w = (rect.width() - 4).max(0);
    let fitted = truncate_fit(weight, px, text, max_w);
    if fitted.is_empty() {
        return;
    }
    let tw = fonts::text_width(weight, px, &fitted);
    let tx = rect.left + (rect.width() - tw) / 2;
    let ty = rect.top + (rect.height() - px as i32) / 2 - 1;
    fonts::draw_text(surf, font, weight, px, tx, ty, &fitted, color, rect);
}

/// Pure-integer Bresenham line segment clipped to `clip`.
fn draw_line_int(
    surf: &mut SurfaceMut<'_>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    thick: i32,
    clip: Rect,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let t = thick.clamp(1, 3);
    loop {
        if t == 1 {
            if clip.contains_point(x0, y0) {
                surf.put_rgb(x0, y0, color);
            }
        } else {
            let r = Rect::from_xywh(x0, y0, t, t).intersect(clip);
            if !r.is_empty() {
                surf.fill_rect(r, color);
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            if x0 == x1 {
                break;
            }
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            if y0 == y1 {
                break;
            }
            err += dx;
            y0 += sy;
        }
    }
}

/// Pure-integer midpoint circle outline clipped to `clip`.
fn draw_circle_outline(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    radius: i32,
    color: Color,
    clip: Rect,
) {
    if radius <= 0 {
        return;
    }
    let mut x = radius;
    let mut y = 0;
    let mut err = 1 - x;
    let mut plot = |px: i32, py: i32| {
        if clip.contains_point(px, py) {
            surf.put_rgb(px, py, color);
        }
    };
    while x >= y {
        plot(cx + x, cy + y);
        plot(cx + y, cy + x);
        plot(cx - y, cy + x);
        plot(cx - x, cy + y);
        plot(cx - x, cy - y);
        plot(cx - y, cy - x);
        plot(cx + y, cy - x);
        plot(cx + x, cy - y);
        y += 1;
        if err < 0 {
            err += 2 * y + 1;
        } else {
            x -= 1;
            err += 2 * (y - x) + 1;
        }
    }
}

/// Draw a classic tilted music notehead (`rx = 6, ry = 4`) — filled or hollow for Half notes.
fn draw_notehead(
    surf: &mut SurfaceMut<'_>,
    cx: i32,
    cy: i32,
    hollow: bool,
    color: Color,
    bg_paper: Color,
    clip: Rect,
) {
    // Slightly tilted ellipse: (dx*4 + dy*2)^2 / 144 + (dy*6 - dx)^2 / 120 <= 1 -> integer scaled
    for dy in -5..=5 {
        for dx in -7..=7 {
            // Rotated ~-18 deg using pure integer shear
            let u = dx * 10 + dy * 3;
            let v = dy * 10 - dx * 3;
            let outer = (u * u) * 16 + (v * v) * 36;
            if outer <= 58_000 {
                let px = cx + dx;
                let py = cy + dy;
                if clip.contains_point(px, py) {
                    if hollow && outer <= 22_500 {
                        surf.put_rgb(px, py, bg_paper);
                    } else {
                        surf.put_rgb(px, py, color);
                    }
                }
            }
        }
    }
}

/// Draw a crisp stylized pixel Treble Clef (G-clef) anchored to the G4 line (`STAFF_TOP_LINE_Y + 36`).
fn draw_treble_clef(surf: &mut SurfaceMut<'_>, cx: i32, clip: Rect) {
    let top_y = STAFF_TOP_LINE_Y;
    let g4_y = top_y + STAFF_LINE_SP * 3; // 220
    let bot_y = STAFF_BOT_LINE_Y;

    // Spine with graceful upper teardrop loop
    draw_line_int(surf, cx, top_y - 16, cx + 6, top_y - 6, INK_DARK, 2, clip);
    draw_line_int(surf, cx + 6, top_y - 6, cx + 5, top_y + 8, INK_DARK, 2, clip);
    draw_line_int(surf, cx + 5, top_y + 8, cx - 5, top_y + 20, INK_DARK, 2, clip);
    draw_line_int(surf, cx - 5, top_y + 20, cx - 9, g4_y + 8, INK_DARK, 2, clip);
    draw_line_int(surf, cx - 9, g4_y + 8, cx - 2, bot_y + 3, INK_DARK, 2, clip);
    draw_line_int(surf, cx - 2, bot_y + 3, cx + 8, bot_y - 2, INK_DARK, 2, clip);
    draw_line_int(surf, cx + 8, bot_y - 2, cx + 10, g4_y - 4, INK_DARK, 2, clip);
    draw_line_int(surf, cx + 10, g4_y - 4, cx + 3, g4_y - 11, INK_DARK, 2, clip);
    draw_line_int(surf, cx + 3, g4_y - 11, cx - 4, g4_y - 5, INK_DARK, 2, clip);
    draw_line_int(surf, cx - 4, g4_y - 5, cx - 2, g4_y + 2, INK_DARK, 2, clip);
    draw_line_int(surf, cx - 2, g4_y + 2, cx + 4, g4_y + 1, INK_DARK, 2, clip);

    // Central vertical stem from upper peak down to lower tail dot
    draw_line_int(surf, cx, top_y - 16, cx - 2, top_y - 6, INK_DARK, 2, clip);
    draw_line_int(surf, cx - 2, top_y - 6, cx + 2, bot_y + 13, INK_DARK, 2, clip);
    draw_line_int(surf, cx + 2, bot_y + 13, cx - 4, bot_y + 16, INK_DARK, 2, clip);
    surf.fill_circle(cx - 5, bot_y + 14, 3, INK_DARK, clip);
}

pub struct App {
    doc: ScoreDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    next_beat_ns: u64,
    semantic_hash: u64,
    audio_out: Option<OptionalAudioOut>,
    audio_buf: Vec<i16>,
    audio_pos: usize,
}

impl App {
    pub fn new() -> Self {
        let mut doc = ScoreDoc::new();
        let now = syscall::clock_ns();
        let ts = now / 1_000_000;
        let interval = doc.beat_interval_ns();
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
            "scorestudio",
            &format!(
                "title={} key={} bpm={}",
                doc.title,
                key_name(doc.key_pc),
                doc.bpm
            ),
        );
        Self {
            doc,
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            next_beat_ns: now.saturating_add(interval),
            semantic_hash: 0,
            audio_out: None,
            audio_buf: Vec::new(),
            audio_pos: 0,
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
            "scorestudio",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn reset_playhead_timer(&mut self) {
        let now = syscall::clock_ns();
        self.next_beat_ns = now.saturating_add(self.doc.beat_interval_ns());
    }

    fn trigger_note_audition(&mut self, midi: u8, chord: Option<ChordSpec>) {
        self.audio_buf = render_note_preview(midi, chord);
        self.audio_pos = 0;
        if self.audio_out.is_none() {
            self.audio_out = OptionalAudioOut::open(SAMPLE_RATE);
        }
        self.pump_audio();
    }

    fn pump_audio(&mut self) {
        if self.audio_pos >= self.audio_buf.len() {
            return;
        }
        if let Some(ref mut ao) = self.audio_out {
            match ao.write_mono_chunk(&self.audio_buf, self.audio_pos) {
                Some(n) => {
                    self.audio_pos = self.audio_pos.saturating_add(n);
                }
                None => {
                    if let Some(old) = self.audio_out.take() {
                        old.close();
                    }
                    self.audio_pos = self.audio_buf.len();
                }
            }
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_target(&mut self, target: UiTarget, right_click: bool) {
        let ts = now_ms();
        match target {
            UiTarget::ImportMid => match self.doc.import_midi_from_fs(&self.fs) {
                Ok(n) => self.doc.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "midi.import",
                    DEFAULT_MIDI_PATH,
                    &format!("{} notes {} BPM", n, self.doc.bpm),
                ),
                Err(e) => {
                    self.doc.status = format!("MIDI import failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, NID_IMPORT_MID, "midi.import", DEFAULT_MIDI_PATH, &e);
                }
            },
            UiTarget::ExportMid => match self.doc.export_midi_to_fs(&mut self.fs) {
                Ok(n) => self.doc.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "midi.export",
                    DEFAULT_MIDI_PATH,
                    &format!("{}B", n),
                ),
                Err(e) => {
                    self.doc.status = format!("MIDI export failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, NID_EXPORT_MID, "midi.export", DEFAULT_MIDI_PATH, &e);
                }
            },
            UiTarget::ExportWav => match self.doc.export_wav_to_fs(&mut self.fs) {
                Ok(n) => self.doc.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "wav.export",
                    DEFAULT_WAV_PATH,
                    &format!("{}B", n),
                ),
                Err(e) => {
                    self.doc.status = format!("WAV export failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, NID_EXPORT_WAV, "wav.export", DEFAULT_WAV_PATH, &e);
                }
            },
            UiTarget::ExportPdf => match self.doc.export_pdf_to_fs(&mut self.fs) {
                Ok(n) => self.doc.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "pdf.export",
                    DEFAULT_PDF_PATH,
                    &format!("{}B", n),
                ),
                Err(e) => {
                    self.doc.status = format!("PDF export failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, NID_EXPORT_PDF, "pdf.export", DEFAULT_PDF_PATH, &e);
                }
            },
            UiTarget::SaveJson => match self.doc.save_json_to_fs(&mut self.fs) {
                Ok(n) => self.doc.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "score.save",
                    DEFAULT_JSON_PATH,
                    &format!("{}B", n),
                ),
                Err(e) => {
                    self.doc.status = format!("Save failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, NID_SAVE_JSON, "score.save", DEFAULT_JSON_PATH, &e);
                }
            },
            UiTarget::LoadJson => match self.doc.load_json_from_fs(&self.fs) {
                Ok(()) => {
                    let title = self.doc.title.clone();
                    self.doc.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "score.load",
                        DEFAULT_JSON_PATH,
                        &title,
                    );
                }
                Err(e) => {
                    self.doc.status = format!("Load failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, NID_LOAD_JSON, "score.load", DEFAULT_JSON_PATH, &e);
                }
            },
            UiTarget::ReloadDemo => {
                self.doc.reload_demo();
                self.doc
                    .sem_log
                    .log_human(ts, NID_RELOAD_DEMO, "reload_demo", "Score", "Dawn Prelude");
            }
            UiTarget::Undo => {
                self.doc.undo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "Score", &st);
            }
            UiTarget::Redo => {
                self.doc.redo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "Score", &st);
            }
            UiTarget::TransposeDown => {
                self.doc.transpose(-1);
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_TRANSPOSE_DOWN, "transpose", "Score", &st);
            }
            UiTarget::TransposeUp => {
                self.doc.transpose(1);
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_TRANSPOSE_UP, "transpose", "Score", &st);
            }
            UiTarget::StepPrev => {
                self.doc.step_prev();
                self.doc.sem_log.log_human(
                    ts,
                    NID_STEP_PREV,
                    "step",
                    "Staff",
                    &format!("step={}", self.doc.selected_step),
                );
            }
            UiTarget::PlayPause => {
                self.doc.toggle_play();
                self.doc.sem_log.log_human(
                    ts,
                    NID_PLAY_PAUSE,
                    "playback",
                    "Transport",
                    if self.doc.playing { "play" } else { "pause" },
                );
                if self.doc.playing {
                    self.reset_playhead_timer();
                    if let Some(p) = self.doc.steps[self.doc.playhead_step].pitch {
                        let ch = if self.doc.playhead_step % BEATS_PER_BAR == 0 {
                            Some(self.doc.active_chord())
                        } else {
                            None
                        };
                        self.trigger_note_audition(p, ch);
                    }
                }
            }
            UiTarget::StepNext => {
                self.doc.step_next();
                self.doc.sem_log.log_human(
                    ts,
                    NID_STEP_NEXT,
                    "step",
                    "Staff",
                    &format!("step={}", self.doc.selected_step),
                );
            }
            UiTarget::BpmDown => {
                self.doc.adjust_bpm(-4);
                self.doc.sem_log.log_human(
                    ts,
                    NID_BPM_DOWN,
                    "tempo",
                    "Tempo",
                    &format!("{} BPM", self.doc.bpm),
                );
            }
            UiTarget::BpmUp => {
                self.doc.adjust_bpm(4);
                self.doc.sem_log.log_human(
                    ts,
                    NID_BPM_UP,
                    "tempo",
                    "Tempo",
                    &format!("{} BPM", self.doc.bpm),
                );
            }
            UiTarget::Duration(i) => {
                if let Some(&tool) = EntryTool::ALL.get(i) {
                    self.doc.set_entry_tool(tool);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_DUR_BASE + i as u32,
                        "tool",
                        tool.name(),
                        "select",
                    );
                }
            }
            UiTarget::AppendNote => {
                self.doc.append_note();
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_APPEND_NOTE, "append", "Staff", &st);
                if let Some(p) = self.doc.active_step_pitch() {
                    self.trigger_note_audition(p, None);
                }
            }
            UiTarget::ClearStep => {
                self.doc.clear_current_step();
                self.doc.sem_log.log_human(
                    ts,
                    NID_CLEAR_STEP,
                    "clear_step",
                    "Staff",
                    &format!("step={}", self.doc.selected_step),
                );
            }
            UiTarget::Scale(i) => {
                let sc = ScaleKind::from_index(i);
                self.doc.set_scale(sc);
                self.doc.sem_log.log_human(
                    ts,
                    NID_SCALE_BASE + i as u32,
                    "scale",
                    sc.name(),
                    "select",
                );
            }
            UiTarget::Progression(i) => {
                if let Some(&preset) = ProgressionPreset::ALL.get(i) {
                    self.doc.apply_progression(preset);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_PROG_BASE + i as u32,
                        "progression",
                        preset.title(),
                        &self.doc.chords_summary(),
                    );
                }
            }
            UiTarget::CycleChord => {
                let b = self.doc.active_bar();
                self.doc.cycle_bar_chord_quality(b);
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_CYCLE_CHORD, "chord.cycle", "Harmony", &st);
            }
            UiTarget::BarSelect(b) => {
                if right_click {
                    self.doc.cycle_bar_chord_quality(b);
                    let st = self.doc.status.clone();
                    self.doc.sem_log.log_human(
                        ts,
                        NID_BAR_BASE + b as u32,
                        "chord.cycle",
                        &format!("Bar {}", b + 1),
                        &st,
                    );
                } else {
                    self.doc.select_bar(b);
                    let chord = self.doc.chords[b.min(NUM_BARS - 1)];
                    self.doc.sem_log.log_human(
                        ts,
                        NID_BAR_BASE + b as u32,
                        "bar.select",
                        &format!("Bar {}", b + 1),
                        &chord.symbol(self.doc.flats()),
                    );
                    let root_m = 60 + chord.root_pc;
                    self.trigger_note_audition(root_m, Some(chord));
                }
            }
            UiTarget::CircleKey(slot) => {
                let pc = FIFTHS_ORDER[slot % 12];
                self.doc.set_key(pc);
                self.doc.sem_log.log_human(
                    ts,
                    NID_KEY_BASE + (slot % 12) as u32,
                    "key",
                    key_name(pc),
                    "select",
                );
            }
            UiTarget::StaffNote(step, dpos) => {
                self.doc.click_staff(step, dpos, right_click);
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_STAFF, "staff.edit", "Treble Staff", &st);
                if let Some(p) = self.doc.steps[step.min(NUM_STEPS - 1)].pitch {
                    self.trigger_note_audition(p, None);
                }
            }
            UiTarget::PianoKey(midi) => {
                self.doc.click_piano_key(midi);
                let name = midi_note_name(midi, self.doc.flats());
                self.doc.sem_log.log_human(
                    ts,
                    NID_PIANO_BASE + (midi.saturating_sub(MIN_MIDI)) as u32,
                    "piano.key",
                    &name,
                    &format!("step={}", self.doc.selected_step),
                );
                self.trigger_note_audition(midi, None);
            }
            UiTarget::FretDot(row, fret) => {
                let raw = guitar_midi(row, fret);
                self.doc.click_fretboard(raw);
                self.doc.sem_log.log_human(
                    ts,
                    NID_FRETBOARD,
                    "fret.edit",
                    "Guitar Fretboard",
                    &format!("str={} fret={}", row, fret),
                );
                if let Some(p) = self.doc.active_step_pitch() {
                    self.trigger_note_audition(p, None);
                }
            }
        }
    }

    fn handle_key(&mut self, vk: u16, modifiers: u32, ch_input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (modifiers & MOD_CTRL) != 0;
        let ch = if ch_input >= 0x20 && ch_input <= 0x7E {
            Some(ch_input as u8 as char)
        } else {
            vk_to_ascii(vk, modifiers).map(|b| b as char)
        };

        if ctrl {
            if let Some(c_ch) = ch {
                match c_ch.to_ascii_lowercase() {
                    'z' => {
                        self.doc.undo();
                        let st = self.doc.status.clone();
                        self.doc
                            .sem_log
                            .log_human(ts, NID_UNDO, "key.undo", "Score", &st);
                        return true;
                    }
                    'y' => {
                        self.doc.redo();
                        let st = self.doc.status.clone();
                        self.doc
                            .sem_log
                            .log_human(ts, NID_REDO, "key.redo", "Score", &st);
                        return true;
                    }
                    's' => {
                        self.handle_target(UiTarget::SaveJson, false);
                        return true;
                    }
                    'e' => {
                        self.handle_target(UiTarget::ExportMid, false);
                        return true;
                    }
                    _ => {}
                }
            }
        }

        match vk {
            VK_SPACE => {
                self.handle_target(UiTarget::PlayPause, false);
                return true;
            }
            VK_LEFT => {
                self.doc.step_prev();
                self.doc.sem_log.log_human(
                    ts,
                    NID_STEP_PREV,
                    "key.step",
                    "Staff",
                    &format!("step={}", self.doc.selected_step),
                );
                return true;
            }
            VK_RIGHT => {
                self.doc.step_next();
                self.doc.sem_log.log_human(
                    ts,
                    NID_STEP_NEXT,
                    "key.step",
                    "Staff",
                    &format!("step={}", self.doc.selected_step),
                );
                return true;
            }
            VK_UP => {
                self.doc.transpose(1);
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_TRANSPOSE_UP, "key.transpose", "Score", &st);
                return true;
            }
            VK_DOWN => {
                self.doc.transpose(-1);
                let st = self.doc.status.clone();
                self.doc
                    .sem_log
                    .log_human(ts, NID_TRANSPOSE_DOWN, "key.transpose", "Score", &st);
                return true;
            }
            VK_BACK | VK_DELETE => {
                self.doc.clear_current_step();
                self.doc.sem_log.log_human(
                    ts,
                    NID_CLEAR_STEP,
                    "key.clear_step",
                    "Staff",
                    &format!("step={}", self.doc.selected_step),
                );
                return true;
            }
            _ => {}
        }

        if let Some(k) = ch {
            match k.to_ascii_lowercase() {
                '1' => {
                    self.handle_target(UiTarget::Duration(0), false);
                    return true;
                }
                '2' => {
                    self.handle_target(UiTarget::Duration(1), false);
                    return true;
                }
                '3' => {
                    self.handle_target(UiTarget::Duration(2), false);
                    return true;
                }
                '4' => {
                    self.handle_target(UiTarget::Duration(3), false);
                    return true;
                }
                // 2-octave computer keyboard piano mapping
                'z' => { self.handle_target(UiTarget::PianoKey(60), false); return true; }
                's' => { self.handle_target(UiTarget::PianoKey(61), false); return true; }
                'x' => { self.handle_target(UiTarget::PianoKey(62), false); return true; }
                'd' => { self.handle_target(UiTarget::PianoKey(63), false); return true; }
                'c' => { self.handle_target(UiTarget::PianoKey(64), false); return true; }
                'v' => { self.handle_target(UiTarget::PianoKey(65), false); return true; }
                'g' => { self.handle_target(UiTarget::PianoKey(66), false); return true; }
                'b' => { self.handle_target(UiTarget::PianoKey(67), false); return true; }
                'h' => { self.handle_target(UiTarget::PianoKey(68), false); return true; }
                'n' => { self.handle_target(UiTarget::PianoKey(69), false); return true; }
                'j' => { self.handle_target(UiTarget::PianoKey(70), false); return true; }
                'm' => { self.handle_target(UiTarget::PianoKey(71), false); return true; }
                'q' => { self.handle_target(UiTarget::PianoKey(72), false); return true; }
                'w' => { self.handle_target(UiTarget::PianoKey(74), false); return true; }
                'e' => { self.handle_target(UiTarget::PianoKey(76), false); return true; }
                'r' => { self.handle_target(UiTarget::PianoKey(77), false); return true; }
                't' => { self.handle_target(UiTarget::PianoKey(79), false); return true; }
                'y' => { self.handle_target(UiTarget::PianoKey(81), false); return true; }
                'u' => { self.handle_target(UiTarget::PianoKey(83), false); return true; }
                'i' => { self.handle_target(UiTarget::PianoKey(84), false); return true; }
                _ => {}
            }
        }
        false
    }

    fn draw_pill_btn(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        rect: Rect,
        label: &str,
        active: bool,
        hovered: bool,
        accent: Color,
        enabled: bool,
    ) {
        let bg = if !enabled {
            mix_color(c(p.inset), c(p.surface), 40)
        } else if active {
            mix_color(c(p.raised), accent, 32)
        } else if hovered {
            mix_color(c(p.raised), accent, 18)
        } else {
            c(p.raised)
        };
        let border = if !enabled {
            mix_color(c(p.line), c(p.inset), 55)
        } else if active {
            accent
        } else if hovered {
            mix_color(c(p.line), accent, 55)
        } else {
            c(p.line)
        };
        let fg = if !enabled {
            c(p.muted)
        } else if active {
            Color::rgb(252, 254, 255)
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let weight = if active { Weight::Bold } else { Weight::Regular };
        draw_text_center_fit(surf, &self.font, weight, 12, rect, label, fg);
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let palette = *desktop_theme().palette();
        {
            let mut surf = client.surface_mut(win);
            widgets::draw_window_frame(&mut surf, &self.font, "ScoreStudio", win.active, true);

            // Studio workspace background
            surf.fill_rect(Rect::new(1, 32, WIN_W - 1, WIN_H - 1), c(palette.surface));

            self.draw_toolbar(&mut surf, &palette);
            self.draw_theory_bar(&mut surf, &palette);
            self.draw_staff_card(&mut surf, &palette);
            self.draw_circle_card(&mut surf, &palette);
            self.draw_piano_card(&mut surf, &palette);
            self.draw_fretboard_card(&mut surf, &palette);
            self.draw_status_bar(&mut surf, &palette);
        }
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(TOOLBAR_RECT, 6, c(p.inset));
        surf.draw_rounded_outline(TOOLBAR_RECT, 6, c(p.line));

        let hv = self.hover;
        self.draw_pill_btn(surf, p, layout::import_mid_rect(), "In .mid", false, hv == Some(UiTarget::ImportMid), SKY, true);
        self.draw_pill_btn(surf, p, layout::export_mid_rect(), "MIDI", false, hv == Some(UiTarget::ExportMid), EMERALD, true);
        self.draw_pill_btn(surf, p, layout::export_wav_rect(), "WAV", false, hv == Some(UiTarget::ExportWav), GOLD, true);
        self.draw_pill_btn(surf, p, layout::export_pdf_rect(), "PDF", false, hv == Some(UiTarget::ExportPdf), ROSE, true);
        self.draw_pill_btn(surf, p, layout::save_json_rect(), "Save", false, hv == Some(UiTarget::SaveJson), SKY, true);
        self.draw_pill_btn(surf, p, layout::load_json_rect(), "Load", false, hv == Some(UiTarget::LoadJson), SKY, true);
        self.draw_pill_btn(surf, p, layout::reload_demo_rect(), "Demo", false, hv == Some(UiTarget::ReloadDemo), INDIGO, true);

        // Separator
        surf.fill_rect(Rect::new(382, 39, 383, 59), c(p.line));

        self.draw_pill_btn(surf, p, layout::undo_rect(), "Undo", false, hv == Some(UiTarget::Undo), SKY, self.doc.can_undo());
        self.draw_pill_btn(surf, p, layout::redo_rect(), "Redo", false, hv == Some(UiTarget::Redo), SKY, self.doc.can_redo());
        self.draw_pill_btn(surf, p, layout::transpose_down_rect(), "-1 st", false, hv == Some(UiTarget::TransposeDown), GOLD, true);
        self.draw_pill_btn(surf, p, layout::transpose_up_rect(), "+1 st", false, hv == Some(UiTarget::TransposeUp), GOLD, true);

        // Separator
        surf.fill_rect(Rect::new(588, 39, 589, 59), c(p.line));

        self.draw_pill_btn(surf, p, layout::step_prev_rect(), "Prev", false, hv == Some(UiTarget::StepPrev), SKY, true);
        let play_lbl = if self.doc.playing { "Pause" } else { "Play" };
        self.draw_pill_btn(surf, p, layout::play_pause_rect(), play_lbl, self.doc.playing, hv == Some(UiTarget::PlayPause), EMERALD, true);
        self.draw_pill_btn(surf, p, layout::step_next_rect(), "Next", false, hv == Some(UiTarget::StepNext), SKY, true);

        self.draw_pill_btn(surf, p, layout::bpm_down_rect(), "-", false, hv == Some(UiTarget::BpmDown), GOLD, self.doc.bpm > 60);
        let br = layout::bpm_val_rect();
        surf.fill_rounded_rect(br, 4, mix_color(c(p.surface), c(p.inset), 55));
        surf.draw_rounded_outline(br, 4, c(p.line));
        let bpm_txt = format!("{} BPM", self.doc.bpm);
        draw_text_center_fit(surf, &self.font, Weight::Bold, 12, br, &bpm_txt, GOLD);
        self.draw_pill_btn(surf, p, layout::bpm_up_rect(), "+", false, hv == Some(UiTarget::BpmUp), GOLD, self.doc.bpm < 180);
    }

    fn draw_theory_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(THEORY_BAR_RECT, 6, c(p.inset));
        surf.draw_rounded_outline(THEORY_BAR_RECT, 6, c(p.line));

        let hv = self.hover;
        for (i, tool) in EntryTool::ALL.iter().copied().enumerate() {
            self.draw_pill_btn(
                surf,
                p,
                layout::dur_rect(i),
                tool.short_label(),
                self.doc.entry_tool == tool,
                hv == Some(UiTarget::Duration(i)),
                CYAN_GLOW,
                true,
            );
        }
        self.draw_pill_btn(surf, p, layout::append_note_rect(), "+Note", false, hv == Some(UiTarget::AppendNote), EMERALD, true);
        self.draw_pill_btn(surf, p, layout::clear_step_rect(), "Clear", false, hv == Some(UiTarget::ClearStep), ROSE, true);

        surf.fill_rect(Rect::new(302, 72, 303, 92), c(p.line));

        for (i, sc) in ScaleKind::ALL.iter().copied().enumerate() {
            self.draw_pill_btn(
                surf,
                p,
                layout::scale_rect(i),
                sc.short_label(),
                self.doc.scale == sc,
                hv == Some(UiTarget::Scale(i)),
                SKY,
                true,
            );
        }

        surf.fill_rect(Rect::new(534, 72, 535, 92), c(p.line));

        for (i, pr) in ProgressionPreset::ALL.iter().copied().enumerate() {
            self.draw_pill_btn(
                surf,
                p,
                layout::prog_rect(i),
                pr.short_label(),
                self.doc.active_progression == Some(pr),
                hv == Some(UiTarget::Progression(i)),
                GOLD,
                true,
            );
        }
    }

    fn draw_staff_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(STAFF_CARD_RECT, 8, c(p.inset));
        surf.draw_rounded_outline(STAFF_CARD_RECT, 8, c(p.line));

        // Card Header Strip
        let header_l = format!(
            "{}  ·  {} {}  ·  {} BPM",
            self.doc.title,
            key_name(self.doc.key_pc),
            self.doc.scale.name(),
            self.doc.bpm
        );
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            14,
            STAFF_CARD_RECT.left + 10,
            STAFF_CARD_RECT.top + 6,
            390,
            &header_l,
            c(p.text),
            STAFF_CARD_RECT,
        );

        let step = self.doc.active_step();
        let header_r = format!(
            "Bar {}.{} · {}",
            step / BEATS_PER_BAR + 1,
            step % BEATS_PER_BAR + 1,
            self.doc.describe_step(step)
        );
        let rw = fonts::text_width(Weight::Regular, 12, &header_r).min(210);
        draw_text_fit(
            surf,
            &self.font,
            Weight::Regular,
            12,
            STAFF_CARD_RECT.right - rw - 10,
            STAFF_CARD_RECT.top + 8,
            210,
            &header_r,
            CYAN_GLOW,
            STAFF_CARD_RECT,
        );

        // Bright Sheet-Music Parchment Canvas
        surf.fill_rounded_rect(STAFF_PAPER_RECT, 6, PAPER_BG);
        surf.draw_rounded_outline(STAFF_PAPER_RECT, 6, PAPER_BORDER);

        // Subtle alternating measure shading for Bar 2 and Bar 4
        for b in [1usize, 3] {
            let bx = STAFF_GRID_X + (b as i32) * STAFF_BAR_W;
            let bar_r = Rect::new(bx, STAFF_PAPER_RECT.top + 2, bx + STAFF_BAR_W, STAFF_PAPER_RECT.bottom - 2);
            surf.fill_rect(bar_r, PAPER_ALT);
        }

        // Active Step / Playhead Column Highlight
        let active_x = STAFF_GRID_X + (step as i32) * STAFF_STEP_W;
        let col_r = Rect::new(
            active_x + 1,
            STAFF_PAPER_RECT.top + 22,
            active_x + STAFF_STEP_W - 1,
            STAFF_PAPER_RECT.bottom - 2,
        );
        let hl_color = if self.doc.playing { CYAN_GLOW } else { GOLD };
        surf.fill_rect_alpha(col_r, hl_color, 44);
        let playhead_x = layout::staff_x_for_step(step);
        surf.fill_rect(
            Rect::new(playhead_x, STAFF_TOP_LINE_Y - 14, playhead_x + 1, STAFF_BOT_LINE_Y + 22),
            if self.doc.playing { Color::rgb(14, 165, 233) } else { GOLD_DARK },
        );

        // Hover ghost preview on staff
        if let Some(UiTarget::StaffNote(h_step, h_pos)) = self.hover {
            let hx = layout::staff_x_for_step(h_step);
            let hy = layout::staff_y_for_diatonic(h_pos);
            surf.fill_circle(hx, hy, 5, Color::rgb(198, 214, 236), STAFF_PAPER_RECT);
        }

        // 5 Treble Staff Lines (F5, D5, B4, G4, E4)
        for li in 0..5 {
            let y = STAFF_TOP_LINE_Y + li * STAFF_LINE_SP;
            surf.fill_rect(Rect::new(22, y, 620, y + 1), INK_STAFF);
        }
        // Opening vertical barline
        surf.fill_rect(Rect::new(22, STAFF_TOP_LINE_Y, 24, STAFF_BOT_LINE_Y + 1), INK_DARK);

        // Treble Clef (G-Clef)
        draw_treble_clef(surf, 40, STAFF_PAPER_RECT);

        // Key Signature Sharps / Flats
        let sig_acc = key_sig_accidentals(self.doc.key_pc, self.doc.scale);
        let mut sx = 55;
        if sig_acc > 0 {
            for &pos in SHARP_SIG_POS.iter().take(sig_acc as usize) {
                let y = layout::staff_y_for_diatonic(pos) - 7;
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, sx, y, "#", INK_DARK, STAFF_PAPER_RECT);
                sx += 6;
            }
        } else if sig_acc < 0 {
            for &pos in FLAT_SIG_POS.iter().take((-sig_acc) as usize) {
                let y = layout::staff_y_for_diatonic(pos) - 7;
                fonts::draw_text(surf, &self.font, Weight::Bold, 12, sx, y, "b", INK_DARK, STAFF_PAPER_RECT);
                sx += 6;
            }
        }

        // Time Signature 4/4
        let tx = sx.max(82).min(88);
        fonts::draw_text(surf, &self.font, Weight::Bold, 16, tx, STAFF_TOP_LINE_Y + 2, "4", INK_DARK, STAFF_PAPER_RECT);
        fonts::draw_text(surf, &self.font, Weight::Bold, 16, tx, STAFF_TOP_LINE_Y + 26, "4", INK_DARK, STAFF_PAPER_RECT);

        // Measure Barlines + Final Double Barline
        for b in 1..NUM_BARS {
            let bx = STAFF_GRID_X + (b as i32) * STAFF_BAR_W;
            surf.fill_rect(Rect::new(bx, STAFF_TOP_LINE_Y, bx + 1, STAFF_BOT_LINE_Y + 1), INK_DARK);
        }
        let end_x = STAFF_GRID_X + (NUM_BARS as i32) * STAFF_BAR_W;
        surf.fill_rect(Rect::new(end_x - 4, STAFF_TOP_LINE_Y, end_x - 3, STAFF_BOT_LINE_Y + 1), INK_DARK);
        surf.fill_rect(Rect::new(end_x, STAFF_TOP_LINE_Y, end_x + 3, STAFF_BOT_LINE_Y + 1), INK_DARK);

        // Bar Chord Symbols (C, G, Am, F) above measures
        let flats = self.doc.flats();
        let active_bar = self.doc.active_bar();
        for b in 0..NUM_BARS {
            let bx = STAFF_GRID_X + (b as i32) * STAFF_BAR_W + 6;
            let sym = self.doc.chords[b].symbol(flats);
            let badge_r = Rect::from_xywh(bx, STAFF_PAPER_RECT.top + 4, 52, 18);
            if b == active_bar {
                surf.fill_rounded_rect(badge_r, 4, Color::rgb(219, 234, 254));
                surf.draw_rounded_outline(badge_r, 4, INK_CHORD);
            }
            draw_text_fit(
                surf,
                &self.font,
                Weight::Bold,
                14,
                bx + 5,
                STAFF_PAPER_RECT.top + 5,
                46,
                &sym,
                INK_CHORD,
                STAFF_PAPER_RECT,
            );
        }

        // Render all 16 Steps (Notes, Stems, Flags, Ledger Lines, Accidentals, Rests)
        for s in 0..NUM_STEPS {
            let ev = self.doc.steps[s];
            let nx = layout::staff_x_for_step(s);
            let is_cur = s == step;
            let note_col = if is_cur { INK_ACTIVE } else { INK_DARK };
            let bar_paper = if (s / BEATS_PER_BAR) % 2 == 1 { PAPER_ALT } else { PAPER_BG };

            match ev.pitch {
                Some(midi) => {
                    let (pos, acc) = diatonic_pos_and_accidental(midi, flats);
                    let ny = layout::staff_y_for_diatonic(pos);

                    // Ledger lines (C4 = pos 0; A5 = pos 12; C6 = pos 14)
                    if pos <= 0 {
                        let ly = layout::staff_y_for_diatonic(0);
                        surf.fill_rect(Rect::new(nx - 10, ly, nx + 11, ly + 1), INK_STAFF);
                    }
                    if pos >= 12 {
                        let ly = layout::staff_y_for_diatonic(12);
                        surf.fill_rect(Rect::new(nx - 10, ly, nx + 11, ly + 1), INK_STAFF);
                    }
                    if pos >= 14 {
                        let ly = layout::staff_y_for_diatonic(14);
                        surf.fill_rect(Rect::new(nx - 10, ly, nx + 11, ly + 1), INK_STAFF);
                    }

                    // Accidental if outside C-major white line
                    if acc != 0 {
                        let g = if acc > 0 { "#" } else { "b" };
                        fonts::draw_text(
                            surf,
                            &self.font,
                            Weight::Bold,
                            12,
                            nx - 15,
                            ny - 7,
                            g,
                            note_col,
                            STAFF_PAPER_RECT,
                        );
                    }

                    // Tilted oval notehead (hollow for Half, filled for Quarter/Eighth)
                    draw_notehead(
                        surf,
                        nx,
                        ny,
                        ev.duration == NoteDuration::Half,
                        note_col,
                        bar_paper,
                        STAFF_PAPER_RECT,
                    );

                    // Stem: UP on right if pos < 6 (below B4), DOWN on left if pos >= 6
                    if pos < 6 {
                        let sx = nx + 5;
                        let sy_top = ny - 30;
                        surf.fill_rect(Rect::new(sx, sy_top, sx + 2, ny), note_col);
                        if ev.duration == NoteDuration::Eighth {
                            draw_line_int(surf, sx + 1, sy_top, sx + 9, sy_top + 7, note_col, 2, STAFF_PAPER_RECT);
                            draw_line_int(surf, sx + 9, sy_top + 7, sx + 6, sy_top + 16, note_col, 2, STAFF_PAPER_RECT);
                        }
                    } else {
                        let sx = nx - 6;
                        let sy_bot = ny + 30;
                        surf.fill_rect(Rect::new(sx, ny, sx + 2, sy_bot), note_col);
                        if ev.duration == NoteDuration::Eighth {
                            draw_line_int(surf, sx + 1, sy_bot, sx + 9, sy_bot - 7, note_col, 2, STAFF_PAPER_RECT);
                            draw_line_int(surf, sx + 9, sy_bot - 7, sx + 6, sy_bot - 16, note_col, 2, STAFF_PAPER_RECT);
                        }
                    }

                    // Crisp pitch caption at bottom of parchment column
                    let lbl = midi_note_name(midi, flats);
                    let lbl_r = Rect::from_xywh(nx - 15, STAFF_PAPER_RECT.bottom - 17, 30, 15);
                    draw_text_center_fit(
                        surf,
                        &self.font,
                        if is_cur { Weight::Bold } else { Weight::Regular },
                        12,
                        lbl_r,
                        &lbl,
                        if is_cur { INK_CHORD } else { INK_STAFF },
                    );
                }
                None => {
                    // Quarter Rest zig-zag glyph centered on staff
                    let ry = STAFF_TOP_LINE_Y + 12;
                    draw_line_int(surf, nx - 3, ry, nx + 3, ry + 7, note_col, 2, STAFF_PAPER_RECT);
                    draw_line_int(surf, nx + 3, ry + 7, nx - 4, ry + 15, note_col, 2, STAFF_PAPER_RECT);
                    draw_line_int(surf, nx - 4, ry + 15, nx + 3, ry + 23, note_col, 2, STAFF_PAPER_RECT);
                    let lbl_r = Rect::from_xywh(nx - 15, STAFF_PAPER_RECT.bottom - 17, 30, 15);
                    draw_text_center_fit(surf, &self.font, Weight::Regular, 12, lbl_r, "-", INK_STAFF);
                }
            }
        }

        // Bottom Bar & Chord Controls Row (`y = 278..302`)
        let hv = self.hover;
        self.draw_pill_btn(
            surf,
            p,
            layout::cycle_chord_rect(),
            "Chord Type",
            false,
            hv == Some(UiTarget::CycleChord),
            INDIGO,
            true,
        );
        for b in 0..NUM_BARS {
            let sym = self.doc.chords[b].symbol(flats);
            let lbl = format!("Bar {}: {}", b + 1, sym);
            self.draw_pill_btn(
                surf,
                p,
                layout::bar_btn_rect(b),
                &lbl,
                b == active_bar,
                hv == Some(UiTarget::BarSelect(b)),
                INK_CHORD,
                true,
            );
        }
    }

    fn draw_circle_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(CIRCLE_CARD_RECT, 8, c(p.inset));
        surf.draw_rounded_outline(CIRCLE_CARD_RECT, 8, c(p.line));

        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            CIRCLE_CARD_RECT.left + 10,
            CIRCLE_CARD_RECT.top + 6,
            148,
            "CIRCLE OF FIFTHS",
            c(p.muted),
            CIRCLE_CARD_RECT,
        );
        let key_badge = format!("{} {}", key_name(self.doc.key_pc), self.doc.scale.short_label());
        let kw = fonts::text_width(Weight::Bold, 12, &key_badge).min(64);
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            CIRCLE_CARD_RECT.right - kw - 10,
            CIRCLE_CARD_RECT.top + 6,
            64,
            &key_badge,
            GOLD,
            CIRCLE_CARD_RECT,
        );

        // Outer & Inner concentric rings
        draw_circle_outline(surf, CIRCLE_CX, CIRCLE_CY, CIRCLE_R_OUT, mix_color(c(p.line), c(p.surface), 30), CIRCLE_CARD_RECT);
        draw_circle_outline(surf, CIRCLE_CX, CIRCLE_CY, CIRCLE_R_IN, mix_color(c(p.line), c(p.inset), 45), CIRCLE_CARD_RECT);

        // Highlight diatonic harmony triangle connecting IV - I - V
        let active_slot = fifths_slot_for_pc(self.doc.key_pc);
        let iv_slot = (active_slot + 11) % 12;
        let v_slot = (active_slot + 1) % 12;
        let (ax, ay) = circle_offset(active_slot, CIRCLE_R_OUT - 10);
        let (ivx, ivy) = circle_offset(iv_slot, CIRCLE_R_OUT - 10);
        let (vx, vy) = circle_offset(v_slot, CIRCLE_R_OUT - 10);
        draw_line_int(surf, CIRCLE_CX + ax, CIRCLE_CY + ay, CIRCLE_CX + ivx, CIRCLE_CY + ivy, mix_color(EMERALD, c(p.inset), 35), 1, CIRCLE_CARD_RECT);
        draw_line_int(surf, CIRCLE_CX + ax, CIRCLE_CY + ay, CIRCLE_CX + vx, CIRCLE_CY + vy, mix_color(SKY, c(p.inset), 35), 1, CIRCLE_CARD_RECT);
        draw_line_int(surf, CIRCLE_CX + ivx, CIRCLE_CY + ivy, CIRCLE_CX + vx, CIRCLE_CY + vy, mix_color(c(p.line), c(p.inset), 40), 1, CIRCLE_CARD_RECT);

        // Center Hub showing active Key + Relative Minor
        surf.fill_circle(CIRCLE_CX, CIRCLE_CY, 22, c(p.raised), CIRCLE_CARD_RECT);
        draw_circle_outline(surf, CIRCLE_CX, CIRCLE_CY, 22, GOLD, CIRCLE_CARD_RECT);
        draw_text_center_fit(
            surf,
            &self.font,
            Weight::Bold,
            14,
            Rect::from_xywh(CIRCLE_CX - 20, CIRCLE_CY - 14, 40, 16),
            FIFTHS_MAJ_LABELS[active_slot],
            GOLD,
        );
        draw_text_center_fit(
            surf,
            &self.font,
            Weight::Regular,
            12,
            Rect::from_xywh(CIRCLE_CX - 20, CIRCLE_CY + 1, 40, 14),
            FIFTHS_MIN_LABELS[active_slot],
            c(p.muted),
        );

        // 12 Clickable Major Key Nodes around Circle
        for slot in 0..12 {
            let kr = layout::circle_key_rect(slot);
            let is_active = slot == active_slot;
            let is_neighbor = slot == iv_slot || slot == v_slot;
            let is_hover = self.hover == Some(UiTarget::CircleKey(slot));
            let bg = if is_active {
                GOLD
            } else if is_neighbor {
                mix_color(c(p.raised), EMERALD, 30)
            } else if is_hover {
                mix_color(c(p.raised), SKY, 35)
            } else {
                c(p.raised)
            };
            let border = if is_active {
                Color::rgb(254, 240, 138)
            } else if is_neighbor {
                EMERALD
            } else if is_hover {
                SKY
            } else {
                c(p.line)
            };
            let fg = if is_active {
                Color::rgb(18, 22, 32)
            } else {
                c(p.text)
            };
            surf.fill_rounded_rect(kr, 5, bg);
            surf.draw_rounded_outline(kr, 5, border);
            draw_text_center_fit(
                surf,
                &self.font,
                if is_active { Weight::Bold } else { Weight::Regular },
                12,
                kr,
                FIFTHS_MAJ_LABELS[slot],
                fg,
            );
        }

        // Bottom Theory Info Box (`THEORY_INFO_RECT`)
        surf.fill_rounded_rect(THEORY_INFO_RECT, 5, mix_color(c(p.surface), c(p.inset), 40));
        surf.draw_rounded_outline(THEORY_INFO_RECT, 5, c(p.line));
        let scale_str = format!("Scale: {}", scale_notes_string(self.doc.key_pc, self.doc.scale));
        draw_text_fit(
            surf,
            &self.font,
            Weight::Regular,
            12,
            THEORY_INFO_RECT.left + 6,
            THEORY_INFO_RECT.top + 4,
            THEORY_INFO_RECT.width() - 12,
            &scale_str,
            SKY,
            THEORY_INFO_RECT,
        );
        let flats = self.doc.flats();
        let ch = self.doc.active_chord();
        let ch_str = format!(
            "Bar {} {}: {}",
            self.doc.active_bar() + 1,
            ch.symbol(flats),
            ch.tones_string(flats)
        );
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            THEORY_INFO_RECT.left + 6,
            THEORY_INFO_RECT.top + 21,
            THEORY_INFO_RECT.width() - 12,
            &ch_str,
            EMERALD,
            THEORY_INFO_RECT,
        );
    }

    fn draw_piano_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(PIANO_CARD_RECT, 8, c(p.inset));
        surf.draw_rounded_outline(PIANO_CARD_RECT, 8, c(p.line));

        // Card header + color legend
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            PIANO_CARD_RECT.left + 10,
            PIANO_CARD_RECT.top + 7,
            190,
            "PIANO KEYBOARD (C4 - C6)",
            c(p.text),
            PIANO_CARD_RECT,
        );

        // Legend dots on right
        let ly = PIANO_CARD_RECT.top + 13;
        surf.fill_circle(232, ly, 4, GOLD, PIANO_CARD_RECT);
        draw_text_fit(surf, &self.font, Weight::Regular, 12, 239, PIANO_CARD_RECT.top + 6, 36, "Root", c(p.muted), PIANO_CARD_RECT);
        surf.fill_circle(282, ly, 4, EMERALD, PIANO_CARD_RECT);
        draw_text_fit(surf, &self.font, Weight::Regular, 12, 289, PIANO_CARD_RECT.top + 6, 42, "Chord", c(p.muted), PIANO_CARD_RECT);
        surf.fill_circle(339, ly, 4, SKY, PIANO_CARD_RECT);
        draw_text_fit(surf, &self.font, Weight::Regular, 12, 346, PIANO_CARD_RECT.top + 6, 42, "Scale", c(p.muted), PIANO_CARD_RECT);

        // Active pitch telemetry line
        let flats = self.doc.flats();
        let active_pitch = self.doc.active_step_pitch();
        let active_chord = self.doc.active_chord();
        let info = match active_pitch {
            Some(m) => format!(
                "Step {}/16: {} ({} Hz) · {} {}",
                self.doc.active_step() + 1,
                midi_note_name(m, flats),
                midi_to_hz_rounded(m),
                key_name(self.doc.key_pc),
                self.doc.scale.name()
            ),
            None => format!(
                "Step {}/16: Rest · Click any key to insert note",
                self.doc.active_step() + 1
            ),
        };
        draw_text_fit(
            surf,
            &self.font,
            Weight::Regular,
            12,
            PIANO_CARD_RECT.left + 10,
            PIANO_CARD_RECT.top + 26,
            PIANO_CARD_RECT.width() - 20,
            &info,
            CYAN_GLOW,
            PIANO_CARD_RECT,
        );

        // Piano bed frame
        let bed_frame = Rect::new(
            PIANO_BED_RECT.left - 2,
            PIANO_BED_RECT.top - 2,
            PIANO_BED_RECT.right + 2,
            PIANO_BED_RECT.bottom + 2,
        );
        surf.fill_rounded_rect(bed_frame, 5, Color::rgb(12, 16, 24));
        surf.draw_rounded_outline(bed_frame, 5, c(p.line));

        // 1) Draw all 15 White Keys first
        for midi in MIN_MIDI..=MAX_MIDI {
            let (is_black, w_idx) = layout::midi_piano_slot(midi);
            if is_black {
                continue;
            }
            let r = layout::white_key_visual_rect(w_idx);
            let inner = Rect::new(r.left + 1, r.top, r.right - 1, r.bottom - 1);
            let is_active = active_pitch == Some(midi);
            let is_hover = self.hover == Some(UiTarget::PianoKey(midi));
            let pc = midi % 12;
            let in_scale = is_in_scale(midi, self.doc.key_pc, self.doc.scale);
            let in_chord = active_chord.contains_pc(pc);
            let is_root = pc == self.doc.key_pc;

            let key_bg = if is_active {
                Color::rgb(125, 226, 248)
            } else if is_hover {
                Color::rgb(224, 238, 252)
            } else if in_chord {
                Color::rgb(232, 248, 241)
            } else if in_scale {
                Color::rgb(244, 247, 252)
            } else {
                Color::rgb(218, 222, 230)
            };
            surf.fill_rounded_rect(inner, 3, key_bg);
            surf.draw_rounded_outline(inner, 3, Color::rgb(112, 122, 140));

            // Theory dot indicator in lower key band (`y = 476`)
            let cx = inner.left + inner.width() / 2;
            if is_active {
                surf.fill_circle(cx, r.top + BLACK_KEY_H + 22, 6, INK_ACTIVE, inner);
            } else if is_root {
                surf.fill_circle(cx, r.top + BLACK_KEY_H + 22, 5, GOLD, inner);
            } else if in_chord {
                surf.fill_circle(cx, r.top + BLACK_KEY_H + 22, 5, EMERALD, inner);
            } else if in_scale {
                surf.fill_circle(cx, r.top + BLACK_KEY_H + 22, 4, SKY, inner);
            }

            // Key label at bottom of white key (`C4`, `C5`, `C6`, or single letter)
            let lbl = if pc == 0 {
                midi_note_name(midi, flats)
            } else {
                String::from(pc_name(pc, flats))
            };
            let lbl_r = Rect::from_xywh(inner.left, r.bottom - 20, inner.width(), 16);
            draw_text_center_fit(
                surf,
                &self.font,
                if pc == 0 || is_active { Weight::Bold } else { Weight::Regular },
                12,
                lbl_r,
                &lbl,
                if is_active { INK_DARK } else { Color::rgb(46, 54, 70) },
            );
        }

        // 2) Draw all 10 Black Keys on top
        for midi in MIN_MIDI..=MAX_MIDI {
            let (is_black, left_w) = layout::midi_piano_slot(midi);
            if !is_black {
                continue;
            }
            let r = layout::black_key_rect(left_w);
            let is_active = active_pitch == Some(midi);
            let is_hover = self.hover == Some(UiTarget::PianoKey(midi));
            let pc = midi % 12;
            let in_scale = is_in_scale(midi, self.doc.key_pc, self.doc.scale);
            let in_chord = active_chord.contains_pc(pc);
            let is_root = pc == self.doc.key_pc;

            let bg = if is_active {
                CYAN_GLOW
            } else if is_hover {
                Color::rgb(52, 66, 92)
            } else {
                Color::rgb(22, 26, 36)
            };
            let border = if is_active {
                Color::rgb(207, 250, 254)
            } else {
                Color::rgb(64, 74, 94)
            };
            surf.fill_rounded_rect(r, 3, bg);
            surf.draw_rounded_outline(r, 3, border);
            // Subtle glossy upper bevel
            if !is_active {
                surf.fill_rect(Rect::new(r.left + 2, r.top + 2, r.right - 2, r.top + 6), Color::rgb(40, 48, 64));
            }

            let cx = r.left + r.width() / 2;
            let dot_y = r.bottom - 14;
            if is_root {
                surf.fill_circle(cx, dot_y, 4, GOLD, r);
            } else if in_chord {
                surf.fill_circle(cx, dot_y, 4, EMERALD, r);
            } else if in_scale {
                surf.fill_circle(cx, dot_y, 3, SKY, r);
            }
        }

        // Subtle keyboard shortcut hint footer
        draw_text_fit(
            surf,
            &self.font,
            Weight::Regular,
            12,
            PIANO_CARD_RECT.left + 10,
            PIANO_BED_RECT.bottom + 8,
            PIANO_CARD_RECT.width() - 20,
            "Click key to write note · Keys Z-M / Q-I play · Right-click staff = Rest",
            c(p.muted),
            PIANO_CARD_RECT,
        );
    }

    fn draw_fretboard_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(FRET_CARD_RECT, 8, c(p.inset));
        surf.draw_rounded_outline(FRET_CARD_RECT, 8, c(p.line));

        let flats = self.doc.flats();
        let active_chord = self.doc.active_chord();
        let active_bar = self.doc.active_bar();
        let chord_sym = active_chord.symbol(flats);
        let voicing = chord_guitar_voicing_low_to_high(active_chord);

        // Header
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            FRET_CARD_RECT.left + 10,
            FRET_CARD_RECT.top + 7,
            260,
            "GUITAR FRETBOARD (E-A-D-G-B-E)",
            c(p.text),
            FRET_CARD_RECT,
        );
        let badge = format!("Bar {}: {}", active_bar + 1, chord_sym);
        let bw = fonts::text_width(Weight::Bold, 12, &badge).min(120);
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            FRET_CARD_RECT.right - bw - 10,
            FRET_CARD_RECT.top + 7,
            120,
            &badge,
            EMERALD,
            FRET_CARD_RECT,
        );

        // Fret Numbers `0..12` above neck
        for f in 0..=GUITAR_MAX_FRET {
            let (cx, _) = layout::fret_dot_center(0, f);
            let nr = Rect::from_xywh(cx - 12, FRET_CARD_RECT.top + 26, 24, 15);
            let f_txt = format!("{f}");
            let is_marker = matches!(f, 3 | 5 | 7 | 9 | 12);
            draw_text_center_fit(
                surf,
                &self.font,
                if is_marker { Weight::Bold } else { Weight::Regular },
                12,
                nr,
                &f_txt,
                if is_marker { GOLD } else { c(p.muted) },
            );
        }

        // Rosewood Fretboard Neck Background
        surf.fill_rounded_rect(FRET_BOARD_RECT, 5, FRET_WOOD);
        surf.draw_rounded_outline(FRET_BOARD_RECT, 5, Color::rgb(98, 76, 62));

        // Darker nut open-string strip + Ivory Nut Bar
        let nut_zone = Rect::new(
            FRET_BOARD_RECT.left + 1,
            FRET_BOARD_RECT.top + 1,
            FRET_BOARD_RECT.left + FRET_NUT_W - 2,
            FRET_BOARD_RECT.bottom - 1,
        );
        surf.fill_rect(nut_zone, FRET_WOOD_DARK);
        surf.fill_rect(
            Rect::new(
                FRET_BOARD_RECT.left + FRET_NUT_W - 3,
                FRET_BOARD_RECT.top + 1,
                FRET_BOARD_RECT.left + FRET_NUT_W + 1,
                FRET_BOARD_RECT.bottom - 1,
            ),
            FRET_NUT,
        );

        // Fret Wires `1..12`
        for f in 1..=GUITAR_MAX_FRET {
            let fx = FRET_BOARD_RECT.left + FRET_NUT_W + (f as i32) * FRET_COL_W;
            if fx < FRET_BOARD_RECT.right {
                surf.fill_rect(
                    Rect::new(fx, FRET_BOARD_RECT.top + 2, fx + 2, FRET_BOARD_RECT.bottom - 2),
                    FRET_WIRE,
                );
            }
        }

        // Pearloid Position Inlay Dots (Frets 3, 5, 7, 9 single; Fret 12 double)
        let mid_y = (FRET_BOARD_RECT.top + FRET_BOARD_RECT.bottom) / 2;
        for f in [3u8, 5, 7, 9] {
            let (cx, _) = layout::fret_dot_center(0, f);
            surf.fill_circle(cx, mid_y, 4, FRET_INLAY, FRET_BOARD_RECT);
        }
        let (cx12, _) = layout::fret_dot_center(0, 12);
        surf.fill_circle(cx12, FRET_BOARD_RECT.top + FRET_ROW_H * 2, 4, FRET_INLAY, FRET_BOARD_RECT);
        surf.fill_circle(cx12, FRET_BOARD_RECT.top + FRET_ROW_H * 4, 4, FRET_INLAY, FRET_BOARD_RECT);

        // 6 Horizontal Guitar Strings (`e B G D A E` top to bottom)
        for row in 0..6 {
            let (_, sy) = layout::fret_dot_center(row, 0);
            let thick = if row >= 3 { 2 } else { 1 };
            let str_col = if row >= 3 {
                Color::rgb(206, 174, 128) // wound bronze strings
            } else {
                Color::rgb(204, 212, 224) // plain steel strings
            };
            surf.fill_rect(
                Rect::new(FRET_BOARD_RECT.left + 2, sy, FRET_BOARD_RECT.right - 2, sy + thick),
                str_col,
            );
            // Tuning label on left margin (`x = 434..454`)
            let lr = Rect::from_xywh(FRET_CARD_RECT.left + 5, sy - 7, 18, 15);
            draw_text_center_fit(surf, &self.font, Weight::Bold, 12, lr, GUITAR_STRING_LABELS[row], c(p.muted));
        }

        // Scale, Chord, and Active Note Dots across all 6 strings x frets 0..=12
        let active_pc = self.doc.active_step_pitch().map(|m| m % 12);
        for row in 0..6 {
            for fret in 0..=GUITAR_MAX_FRET {
                let midi = guitar_midi(row, fret);
                let pc = midi % 12;
                let in_scale = is_in_scale(midi, self.doc.key_pc, self.doc.scale);
                let in_chord = active_chord.contains_pc(pc);
                let is_root = pc == self.doc.key_pc;
                let is_voicing = is_voicing_dot(voicing, row, fret);
                let is_active_pc = active_pc == Some(pc);
                let is_hover = self.hover == Some(UiTarget::FretDot(row, fret));

                if !in_scale && !in_chord && !is_voicing && !is_hover {
                    continue;
                }

                let (cx, cy) = layout::fret_dot_center(row, fret);

                // Glowing cyan outer halo for the active melody note's pitch class
                if is_active_pc && (in_scale || in_chord) {
                    surf.fill_circle(cx, cy, 10, CYAN_GLOW, FRET_BOARD_RECT);
                }

                // Bright white chord-diagram ring for playable chord voicing fingers
                if is_voicing {
                    surf.fill_circle(cx, cy, 9, Color::rgb(255, 255, 255), FRET_BOARD_RECT);
                }

                let (dot_r, dot_col, txt_col) = if is_root {
                    (7, GOLD, Color::rgb(18, 22, 32))
                } else if is_voicing || in_chord {
                    (7, EMERALD, Color::rgb(12, 26, 20))
                } else if in_scale {
                    (6, SKY, Color::rgb(12, 24, 38))
                } else {
                    (5, c(p.raised), c(p.text))
                };
                surf.fill_circle(cx, cy, dot_r, dot_col, FRET_BOARD_RECT);

                // Crisp single/two-char note name on Root & Voicing/Chord dots
                if is_root || is_voicing {
                    let note_lbl = pc_name(pc, flats);
                    let nr = Rect::from_xywh(cx - 8, cy - 6, 16, 13);
                    draw_text_center_fit(surf, &self.font, Weight::Bold, 12, nr, note_lbl, txt_col);
                }
            }
        }

        // Bottom Voicing Summary & Legend Strip (`y = 510..544`)
        let tab = format_voicing_tab(voicing);
        let footer_l = format!("Voicing {}: {}  (White ring = Chord fingering)", chord_sym, tab);
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            FRET_CARD_RECT.left + 10,
            FRET_BOARD_RECT.bottom + 8,
            FRET_CARD_RECT.width() - 20,
            &footer_l,
            GOLD,
            FRET_CARD_RECT,
        );
        draw_text_fit(
            surf,
            &self.font,
            Weight::Regular,
            12,
            FRET_CARD_RECT.left + 10,
            FRET_BOARD_RECT.bottom + 24,
            FRET_CARD_RECT.width() - 20,
            "Click any fret to enter pitch on staff · Gold=Root · Green=Chord · Blue=Scale",
            c(p.muted),
            FRET_CARD_RECT,
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let line = format!(
            "ScoreStudio  |  {} {}  |  {} BPM  |  Step {}/16  |  Notes: {}  |  {}",
            key_name(self.doc.key_pc),
            self.doc.scale.name(),
            self.doc.bpm,
            self.doc.active_step() + 1,
            self.doc.note_count(),
            self.doc.status
        );
        draw_text_fit(
            surf,
            &self.font,
            Weight::Regular,
            12,
            10,
            STATUS_RECT.top + 6,
            STATUS_RECT.width() - 20,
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
        "ScoreStudio",
    ) else {
        return 2;
    };

    // Heap-boxed App guarantees minimal bare-metal 64 KiB user stack usage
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
                UiEvent::Disconnected => {
                    if let Some(ao) = app.audio_out.take() {
                        ao.close();
                    }
                    return 0;
                }
                UiEvent::CloseRequest(_) => {
                    app.log_exit(&mut client, win.wid, "close_request");
                    if let Some(ao) = app.audio_out.take() {
                        ao.close();
                    }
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
                        if let Some(ao) = app.audio_out.take() {
                            ao.close();
                        }
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let was_playing = app.doc.playing;
                    let ts = now_ms();
                    let act_nid = act.node_id;
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut io_log = None;
                    let mut logger = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("scorestudio"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut logger,
                        ts,
                        Some(&pre_tree),
                        |nid, action| {
                            let app_ref = &mut *app;
                            let (outcome, io) = semantic::handle_semantic_act_with_io(
                                &mut app_ref.doc,
                                &mut app_ref.fs,
                                nid,
                                action,
                            );
                            io_log = io;
                            outcome
                        },
                    );
                    app.doc.sem_log = logger;
                    if let Some(io) = io_log {
                        if io.ok {
                            app.doc.sem_log.log_file(
                                ts,
                                LogActor::Agent,
                                io.verb,
                                io.path,
                                &io.detail,
                            );
                        } else {
                            app.doc
                                .sem_log
                                .log_error(ts, act_nid, io.verb, io.path, &io.detail);
                        }
                    }
                    if mutated {
                        if app.doc.playing && !was_playing {
                            app.reset_playhead_timer();
                        }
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
                                if let Some(ao) = app.audio_out.take() {
                                    ao.close();
                                }
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if lbtn && win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            if let Some(target) = layout::hit_ui(p.x, p.y) {
                                app.handle_target(target, rbtn && !lbtn);
                                redraw = true;
                                publish_sem = true;
                            }
                        }
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else {
                            let nh = layout::hit_ui(p.x, p.y);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                            let cur = if nh.is_some() { CURSOR_HAND } else { CURSOR_ARROW };
                            let _ = client.set_cursor(cur);
                        }
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        // Advance playhead when playing (startup is strictly PAUSED)
        if app.doc.playing {
            let now = syscall::clock_ns();
            if now >= app.next_beat_ns {
                if let Some(pitch) = app.doc.step_playback() {
                    let chord = if app.doc.playhead_step % BEATS_PER_BAR == 0 {
                        Some(app.doc.active_chord())
                    } else {
                        None
                    };
                    app.trigger_note_audition(pitch, chord);
                }
                let interval = app.doc.beat_interval_ns();
                app.next_beat_ns = now.saturating_add(interval);
                redraw = true;
                publish_sem = true;
            }
        }

        // Non-blocking pump for any active note preview clip
        if app.audio_pos < app.audio_buf.len() {
            app.pump_audio();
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
        if client.is_disconnected() {
            if let Some(ao) = app.audio_out.take() {
                ao.close();
            }
            return 0;
        }

        let audio_active = app.audio_out.is_some() && app.audio_pos < app.audio_buf.len();
        let wait_res = if app.doc.playing {
            let now = syscall::clock_ns();
            let remain = app.next_beat_ns.saturating_sub(now).max(4_000_000);
            let cap = if audio_active { remain.min(12_000_000) } else { remain };
            client.wait_next(&[], cap).map(|_| ())
        } else if audio_active {
            client.wait_next(&[], 12_000_000).map(|_| ())
        } else {
            client.wait_forever()
        };
        if wait_res.is_err() {
            if let Some(ao) = app.audio_out.take() {
                ao.close();
            }
            return 0;
        }
    }
}
