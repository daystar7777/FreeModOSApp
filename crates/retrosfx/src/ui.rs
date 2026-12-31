//! RetroSFX — Native FreeModOS `uitk` bare-metal retro-modern synth studio renderer & event loop.
//!
//! - Pure integer (`#![deny(clippy::float_arithmetic)]`)
//! - Heap-boxed `App` for 64 KiB bare-metal stack safety
//! - Harmonized with `desktop_theme().palette()` + crisp neon CRT oscilloscope & 8-band LED meter
//! - Guaranteed ZERO text overflow/clipping via `uitk::fonts::text_width` measurement & truncation

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_RETURN, VK_SPACE, VK_UP, WS_VISIBLE,
};

use crate::audio::OptionalAudioOut;
use crate::bank::{now_ms, RetroSfxDoc};
use crate::layout::{
    self, UiTarget, BANK_VISIBLE_ROWS, LEFT_RAIL_RECT, SCOPE_CANVAS_RECT, SCOPE_CARD_RECT,
    SPECTRUM_CANVAS_RECT, SPECTRUM_CARD_RECT, STATUS_RECT, TOOLBAR_RECT, WAVE_BAR_RECT, WIN_H,
    WIN_W, WIN_X, WIN_Y, WORKSPACE_RECT,
};
use crate::model::{FocusField, GeneratorKind, ParamId, Waveform, SAMPLE_RATE};
use crate::semantic;
use crate::synth::{
    compute_scope_columns, eval_adsr_graph_permille, format_db_tenths, EnvLayout, BAND_LABELS,
    SPECTRUM_BANDS,
};

// Neon synth accents for oscilloscope, ADSR curve, spectral meter, and generator badges
const CRT_BG: Color = Color::rgb(9, 14, 24);
const CRT_GRID: Color = Color::rgb(22, 34, 54);
const CRT_ZERO: Color = Color::rgb(44, 68, 102);
const NEON_CYAN: Color = Color::rgb(34, 211, 238);
const NEON_CYAN_CORE: Color = Color::rgb(165, 243, 252);
const NEON_AMBER: Color = Color::rgb(251, 191, 36);
const NEON_EMERALD: Color = Color::rgb(52, 211, 153);
const NEON_ROSE: Color = Color::rgb(251, 113, 133);
const NEON_VIOLET: Color = Color::rgb(167, 139, 250);
const NEON_ORANGE: Color = Color::rgb(251, 146, 60);
const NEON_SKY: Color = Color::rgb(56, 189, 248);
const NEON_PINK: Color = Color::rgb(244, 114, 182);

const GEN_ACCENTS: [Color; 8] = [
    NEON_AMBER,   // Pickup/Coin
    NEON_CYAN,    // Laser/Shoot
    NEON_ORANGE,  // Explosion
    NEON_EMERALD, // PowerUp
    NEON_ROSE,    // Hit/Hurt
    NEON_SKY,     // Jump
    NEON_VIOLET,  // Blip/Select
    NEON_PINK,    // Mutate
];

const GROUP_TITLES: [&str; 3] = ["ENVELOPE (ADSR)", "PITCH & MOD", "TONE & MIX"];
const GROUP_ACCENTS: [Color; 3] = [NEON_AMBER, NEON_CYAN, NEON_EMERALD];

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
        let prev_len = out.len();
        out.push(ch);
        if fonts::text_width(weight, px, &out) + dots_w > max_w {
            out.truncate(prev_len);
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
fn draw_text_centered(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    rect: Rect,
    text: &str,
    color: Color,
) {
    let max_w = (rect.width() - 6).max(4);
    let fitted = truncate_fit(weight, px, text, max_w);
    if fitted.is_empty() {
        return;
    }
    let tw = fonts::text_width(weight, px, &fitted);
    let tx = rect.left + ((rect.width() - tw) / 2).max(2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, weight, px, tx, ty, &fitted, color, rect);
}

#[allow(clippy::too_many_arguments)]
fn draw_text_right(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    px: u16,
    right_x: i32,
    y: i32,
    max_w: i32,
    text: &str,
    color: Color,
    clip: Rect,
) {
    let fitted = truncate_fit(weight, px, text, max_w);
    if fitted.is_empty() {
        return;
    }
    let tw = fonts::text_width(weight, px, &fitted);
    let tx = (right_x - tw).max(clip.left);
    fonts::draw_text(surf, font, weight, px, tx, y, &fitted, color, clip);
}

/// Pure-integer Bresenham line drawing strictly clipped to `clip`.
fn draw_line_clipped(
    surf: &mut SurfaceMut<'_>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    clip: Rect,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut guard = 0;
    while guard < 2048 {
        if clip.contains_point(x0, y0) {
            surf.put_rgb(x0, y0, color);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = err * 2;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
        guard += 1;
    }
}

/// Draw a tiny 14x10 pixel waveform icon inside each Waveform Selector button.
fn draw_wave_glyph(surf: &mut SurfaceMut<'_>, wf: Waveform, x: i32, y: i32, col: Color, clip: Rect) {
    let w = 14;
    let h = 10;
    let mid = y + h / 2;
    let top = y + 1;
    let bot = y + h - 1;
    match wf {
        Waveform::Square => {
            draw_line_clipped(surf, x, mid, x, top, col, clip);
            draw_line_clipped(surf, x, top, x + 7, top, col, clip);
            draw_line_clipped(surf, x + 7, top, x + 7, bot, col, clip);
            draw_line_clipped(surf, x + 7, bot, x + w, bot, col, clip);
            draw_line_clipped(surf, x + w, bot, x + w, mid, col, clip);
        }
        Waveform::Sawtooth => {
            draw_line_clipped(surf, x, bot, x + 7, top, col, clip);
            draw_line_clipped(surf, x + 7, top, x + 7, bot, col, clip);
            draw_line_clipped(surf, x + 7, bot, x + w, top, col, clip);
        }
        Waveform::Triangle => {
            draw_line_clipped(surf, x, mid, x + 4, top, col, clip);
            draw_line_clipped(surf, x + 4, top, x + 10, bot, col, clip);
            draw_line_clipped(surf, x + 10, bot, x + w, mid, col, clip);
        }
        Waveform::Sine => {
            let pts: [(i32, i32); 7] = [
                (0, 5), (2, 1), (5, 1), (7, 5), (9, 9), (12, 9), (14, 5),
            ];
            for k in 0..pts.len() - 1 {
                draw_line_clipped(
                    surf,
                    x + pts[k].0,
                    y + pts[k].1,
                    x + pts[k + 1].0,
                    y + pts[k + 1].1,
                    col,
                    clip,
                );
            }
        }
        Waveform::Noise => {
            let pts: [(i32, i32); 8] = [
                (0, 5), (2, 1), (4, 8), (6, 2), (8, 9), (10, 3), (12, 7), (14, 4),
            ];
            for k in 0..pts.len() - 1 {
                draw_line_clipped(
                    surf,
                    x + pts[k].0,
                    y + pts[k].1,
                    x + pts[k + 1].0,
                    y + pts[k + 1].1,
                    col,
                    clip,
                );
            }
        }
    }
}

struct AuditionState {
    start_ns: u64,
    duration_ns: u64,
    audio_out: Option<OptionalAudioOut>,
    pcm_sent: usize,
}

pub struct App {
    doc: RetroSfxDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    dragging_slider: Option<ParamId>,
    win_drag: Option<(i32, i32)>,
    audition: Option<AuditionState>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: RetroSfxDoc::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            dragging_slider: None,
            win_drag: None,
            audition: None,
            semantic_hash: 0,
        }
    }

    fn stop_audition(&mut self) {
        if let Some(mut st) = self.audition.take() {
            if let Some(ao) = st.audio_out.take() {
                ao.close();
            }
        }
    }

    fn trigger_audition(&mut self) {
        self.stop_audition();
        self.doc.audition();
        let dur_ms = self.doc.analysis.duration_ms.clamp(120, 3_000) as u64;
        let mut audio_out = OptionalAudioOut::open(SAMPLE_RATE);
        let mut pcm_sent = 0usize;
        if let Some(ref mut ao) = audio_out {
            match ao.write_mono_chunk(&self.doc.pcm, 0) {
                Some(n) => pcm_sent = n,
                None => {
                    if let Some(dead) = audio_out.take() {
                        dead.close();
                    }
                }
            }
        }
        self.audition = Some(AuditionState {
            start_ns: syscall::clock_ns(),
            duration_ns: dur_ms * 1_000_000,
            audio_out,
            pcm_sent,
        });
    }

    fn step_audition(&mut self) -> bool {
        let Some(ref mut st) = self.audition else {
            return false;
        };
        if let Some(ref mut ao) = st.audio_out {
            if st.pcm_sent < self.doc.pcm.len() {
                match ao.write_mono_chunk(&self.doc.pcm, st.pcm_sent) {
                    Some(n) => st.pcm_sent += n,
                    None => {
                        if let Some(dead) = st.audio_out.take() {
                            dead.close();
                        }
                    }
                }
            }
        }
        let now = syscall::clock_ns();
        let elapsed = now.saturating_sub(st.start_ns);
        if elapsed >= st.duration_ns {
            self.stop_audition();
        }
        true
    }

    fn audition_progress_permille(&self) -> Option<i32> {
        let st = self.audition.as_ref()?;
        let elapsed = syscall::clock_ns().saturating_sub(st.start_ns);
        let dur = st.duration_ns.max(1);
        Some(((elapsed.min(dur) * 1000) / dur) as i32)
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
            "retrosfx",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn handle_click(&mut self, target: UiTarget, px: i32) {
        self.doc.focus = FocusField::None;
        let ts = now_ms();
        let (nid, lbl) = semantic::target_node_info(target);
        match target {
            UiTarget::Audition | UiTarget::ScopeCanvas => self.trigger_audition(),
            UiTarget::ExportWav => {
                if let Err(e) = self.doc.export_active_wav(&mut self.fs) {
                    self.doc.status = format!("WAV export failed: {e}");
                }
            }
            UiTarget::ExportAllWav => {
                if let Err(e) = self.doc.export_all_wavs(&mut self.fs) {
                    self.doc.status = format!("Batch WAV failed: {e}");
                }
            }
            UiTarget::SaveBank => {
                if let Err(e) = self.doc.save_bank_json(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                }
            }
            UiTarget::LoadBank => {
                if let Err(e) = self.doc.load_bank_json(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
            }
            UiTarget::Undo => {
                let _ = self.doc.undo();
            }
            UiTarget::Redo => {
                let _ = self.doc.redo();
            }
            UiTarget::BankPathInput => {
                self.doc.focus = FocusField::BankPath;
                self.doc.status = String::from("Editing bank path - Enter to save, Esc to cancel");
            }
            UiTarget::ResetBank => {
                self.stop_audition();
                self.doc.reset_bank();
            }
            UiTarget::Generator(i) => {
                self.doc.apply_generator(GeneratorKind::from_index(i));
                self.trigger_audition();
            }
            UiTarget::PatchNew => {
                if self.doc.new_patch() {
                    self.trigger_audition();
                }
            }
            UiTarget::PatchDup => {
                let _ = self.doc.duplicate_patch();
            }
            UiTarget::PatchDel => {
                let _ = self.doc.delete_patch();
            }
            UiTarget::PatchRow(row) => {
                let idx = self.doc.bank_scroll + row;
                if self.doc.select_patch(idx) {
                    self.trigger_audition();
                }
            }
            UiTarget::PatchNameInput => {
                self.doc.focus = FocusField::PatchName;
                self.doc.status = String::from("Editing patch name - Enter to confirm");
            }
            UiTarget::WaveformBtn(i) => {
                if self.doc.set_waveform(Waveform::from_index(i)) {
                    self.trigger_audition();
                }
            }
            UiTarget::ParamDec(param) => {
                let _ = self.doc.step_param(param, -1);
            }
            UiTarget::ParamInc(param) => {
                let _ = self.doc.step_param(param, 1);
            }
            UiTarget::ParamSlider(param) => {
                let val = layout::slider_x_to_value(param, px);
                self.doc.push_undo();
                let _ = self.doc.set_param(param, val, false);
                self.dragging_slider = Some(param);
            }
        }
        let detail = self.doc.status.clone();
        self.doc.sem_log.log_human(ts, nid, "click", lbl, &detail);
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let ts = now_ms();

        // Textbox focus input handling
        if self.doc.focus != FocusField::None && !ctrl {
            let (nid, lbl) = if self.doc.focus == FocusField::BankPath {
                (semantic::NID_BANK_PATH, "Bank Path")
            } else {
                (semantic::NID_PATCH_NAME, "Patch Name")
            };
            match vk {
                VK_ESCAPE => {
                    self.doc.focus = FocusField::None;
                    self.doc.sem_log.log_human(ts, nid, "key.blur", lbl, "esc");
                    return true;
                }
                VK_RETURN => {
                    if self.doc.focus == FocusField::BankPath {
                        if let Err(e) = self.doc.save_bank_json(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        let p = self.doc.bank_path.clone();
                        self.doc.sem_log.log_human(ts, nid, "text.commit", lbl, &p);
                    } else {
                        if self.doc.active_patch().name.trim().is_empty() {
                            self.doc.active_patch_mut().name = String::from("Untitled SFX");
                        }
                        let n = self.doc.active_patch().name.clone();
                        self.doc.sem_log.log_human(ts, nid, "text.commit", lbl, &n);
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    match self.doc.focus {
                        FocusField::PatchName => {
                            self.doc.active_patch_mut().name.pop();
                            self.doc.dirty = true;
                            let n = self.doc.active_patch().name.clone();
                            self.doc.sem_log.log_human(ts, nid, "text.edit", lbl, &n);
                        }
                        FocusField::BankPath => {
                            self.doc.bank_path.pop();
                            let p = self.doc.bank_path.clone();
                            self.doc.sem_log.log_human(ts, nid, "text.edit", lbl, &p);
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
                            FocusField::PatchName => {
                                if self.doc.active_patch().name.len() < 28 {
                                    self.doc.active_patch_mut().name.push(ch);
                                    self.doc.dirty = true;
                                    let n = self.doc.active_patch().name.clone();
                                    self.doc.sem_log.log_human(ts, nid, "text.edit", lbl, &n);
                                }
                            }
                            FocusField::BankPath => {
                                if self.doc.bank_path.len() < 80 {
                                    self.doc.bank_path.push(ch);
                                    let p = self.doc.bank_path.clone();
                                    self.doc.sem_log.log_human(ts, nid, "text.edit", lbl, &p);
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

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        let ok = self.doc.undo();
                        if ok {
                            self.doc.sem_log.log_human(ts, semantic::NID_UNDO, "shortcut", "Ctrl+Z", "undo");
                        }
                        return ok;
                    }
                    b'y' => {
                        let ok = self.doc.redo();
                        if ok {
                            self.doc.sem_log.log_human(ts, semantic::NID_REDO, "shortcut", "Ctrl+Y", "redo");
                        }
                        return ok;
                    }
                    b's' => {
                        if let Err(e) = self.doc.save_bank_json(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        self.doc.sem_log.log_human(ts, semantic::NID_SAVE_BANK, "shortcut", "Ctrl+S", "save");
                        return true;
                    }
                    b'e' => {
                        if let Err(e) = self.doc.export_active_wav(&mut self.fs) {
                            self.doc.status = format!("WAV export failed: {e}");
                        }
                        self.doc.sem_log.log_human(ts, semantic::NID_EXPORT_WAV, "shortcut", "Ctrl+E", "export_wav");
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_SPACE => {
                self.trigger_audition();
                let name = self.doc.active_patch().name.clone();
                self.doc.sem_log.log_human(ts, semantic::NID_AUDITION, "shortcut", "Space", &name);
                return true;
            }
            VK_UP => {
                if self.doc.selected > 0 {
                    let next = self.doc.selected - 1;
                    self.doc.select_patch(next);
                    self.doc.sem_log.log_human(ts, semantic::NID_BANK_LIST, "key.nav", "SFX Bank", &format!("idx={next}"));
                    return true;
                }
            }
            VK_DOWN => {
                if self.doc.selected + 1 < self.doc.patches.len() {
                    let next = self.doc.selected + 1;
                    self.doc.select_patch(next);
                    self.doc.sem_log.log_human(ts, semantic::NID_BANK_LIST, "key.nav", "SFX Bank", &format!("idx={next}"));
                    return true;
                }
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'1'..=b'5' => {
                    let idx = (b - b'1') as usize;
                    let wf = Waveform::from_index(idx);
                    if self.doc.set_waveform(wf) {
                        self.trigger_audition();
                        self.doc.sem_log.log_human(
                            ts,
                            semantic::NID_WAVE_BASE + idx as u32,
                            "shortcut",
                            wf.label(),
                            "wave",
                        );
                    }
                    return true;
                }
                b'm' | b'r' => {
                    self.doc.apply_generator(GeneratorKind::Mutate);
                    self.trigger_audition();
                    self.doc.sem_log.log_human(ts, semantic::NID_GEN_BASE + 7, "shortcut", "Mutate", "mutate");
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, semantic::visible_bank_count(&self.doc)) {
            Some(UiTarget::BankPathInput | UiTarget::PatchNameInput) => CURSOR_IBEAM,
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
            "RetroSFX - Retro Game Sound-Effect Synthesizer *"
        } else {
            "RetroSFX - Retro Game Sound-Effect Synthesizer"
        };
        widgets::draw_window_frame_themed(
            &mut surf,
            &self.font,
            title,
            win.active,
            true,
            appearance,
        );

        // Main panel surfaces
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );
        surf.fill_rect(LEFT_RAIL_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(LEFT_RAIL_RECT.right - 1, LEFT_RAIL_RECT.top, LEFT_RAIL_RECT.right, LEFT_RAIL_RECT.bottom),
            c(p.line),
        );
        surf.fill_rect(WORKSPACE_RECT, c(p.inset));

        self.draw_toolbar(&mut surf, p);
        self.draw_left_rail(&mut surf, p);
        self.draw_scope_card(&mut surf, p);
        self.draw_spectrum_card(&mut surf, p);
        self.draw_wave_bar(&mut surf, p);
        self.draw_param_deck(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_button(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        rect: Rect,
        label: &str,
        selected: bool,
        hovered: bool,
        enabled: bool,
        primary_accent: Option<Color>,
    ) {
        let (bg, border, fg) = if !enabled {
            (c(p.inset), mix_color(c(p.line), c(p.inset), 50), c(p.muted))
        } else if let Some(ac) = primary_accent {
            let base = if selected || hovered {
                mix_color(ac, Color::rgb(255, 255, 255), 16)
            } else {
                ac
            };
            (mix_color(c(p.inset), base, 34), base, c(p.text))
        } else if selected {
            (c(p.selection), c(p.accent), c(p.on_selection))
        } else if hovered {
            (mix_color(c(p.raised), c(p.accent), 22), c(p.accent), c(p.text))
        } else {
            (c(p.raised), c(p.line), c(p.text))
        };

        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        draw_text_centered(surf, &self.font, Weight::Bold, 12, rect, label, fg);
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let is_aud = self.audition.is_some();
        let aud_label = if is_aud { "> Playing" } else { "> Audition" };
        self.draw_button(
            surf,
            p,
            layout::audition_btn_rect(),
            aud_label,
            is_aud,
            self.hover == Some(UiTarget::Audition),
            true,
            Some(NEON_CYAN),
        );
        self.draw_button(
            surf,
            p,
            layout::export_wav_btn_rect(),
            "Export WAV",
            false,
            self.hover == Some(UiTarget::ExportWav),
            true,
            Some(NEON_EMERALD),
        );
        self.draw_button(
            surf,
            p,
            layout::export_all_btn_rect(),
            "Batch WAV",
            false,
            self.hover == Some(UiTarget::ExportAllWav),
            true,
            None,
        );

        // Separators
        for &sx in &[287, 457, 575] {
            surf.fill_rect(Rect::from_xywh(sx, 40, 1, 20), c(p.line));
        }

        self.draw_button(
            surf,
            p,
            layout::save_bank_btn_rect(),
            "Save .sfx",
            false,
            self.hover == Some(UiTarget::SaveBank),
            true,
            None,
        );
        self.draw_button(
            surf,
            p,
            layout::load_bank_btn_rect(),
            "Load .sfx",
            false,
            self.hover == Some(UiTarget::LoadBank),
            true,
            None,
        );
        self.draw_button(
            surf,
            p,
            layout::undo_btn_rect(),
            "Undo",
            false,
            self.hover == Some(UiTarget::Undo),
            self.doc.can_undo(),
            None,
        );
        self.draw_button(
            surf,
            p,
            layout::redo_btn_rect(),
            "Redo",
            false,
            self.hover == Some(UiTarget::Redo),
            self.doc.can_redo(),
            None,
        );

        // Bank path textbox
        let pr = layout::bank_path_rect();
        let focused = self.doc.focus == FocusField::BankPath;
        surf.fill_rounded_rect(pr, 4, c(p.inset));
        surf.draw_rounded_outline(pr, 4, if focused { NEON_CYAN } else { c(p.line) });
        let display = if focused {
            format!("{}_", self.doc.bank_path)
        } else {
            self.doc.bank_path.clone()
        };
        draw_text_fit(
            surf,
            &self.font,
            Weight::Regular,
            12,
            pr.left + 6,
            pr.top + (pr.height() - FONT_H) / 2,
            pr.width() - 12,
            &display,
            c(p.text),
            pr,
        );

        self.draw_button(
            surf,
            p,
            layout::reset_bank_btn_rect(),
            "Reset",
            false,
            self.hover == Some(UiTarget::ResetBank),
            true,
            None,
        );
    }

    fn draw_left_rail(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Section A: 8 Procedural Generators
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            10,
            74,
            188,
            "GENERATORS (BFXR)",
            c(p.accent),
            LEFT_RAIL_RECT,
        );

        for (i, kind) in GeneratorKind::ALL.iter().copied().enumerate() {
            let r = layout::generator_btn_rect(i);
            let hov = self.hover == Some(UiTarget::Generator(i));
            let acc = GEN_ACCENTS[i];
            let bg = if hov {
                mix_color(c(p.raised), acc, 28)
            } else {
                c(p.raised)
            };
            let border = if hov { acc } else { c(p.line) };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, border);
            // Color-coded left LED accent strip
            surf.fill_rect(Rect::from_xywh(r.left + 2, r.top + 4, 3, r.height() - 8), acc);
            let text_rect = Rect::new(r.left + 8, r.top, r.right - 3, r.bottom);
            draw_text_fit(
                surf,
                &self.font,
                Weight::Bold,
                12,
                text_rect.left,
                r.top + (r.height() - FONT_H) / 2,
                text_rect.width(),
                kind.btn_label(),
                c(p.text),
                text_rect,
            );
        }

        // Divider
        surf.fill_rect(Rect::from_xywh(8, 222, 192, 1), c(p.line));

        // Section B: SFX Bank Manager
        let bank_hdr = format!("SFX BANK ({})", self.doc.patches.len());
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            10,
            227,
            188,
            &bank_hdr,
            c(p.accent),
            LEFT_RAIL_RECT,
        );

        self.draw_button(
            surf,
            p,
            layout::patch_new_rect(),
            "+ New",
            false,
            self.hover == Some(UiTarget::PatchNew),
            self.doc.patches.len() < crate::model::MAX_PATCHES,
            None,
        );
        self.draw_button(
            surf,
            p,
            layout::patch_dup_rect(),
            "Dup",
            false,
            self.hover == Some(UiTarget::PatchDup),
            self.doc.patches.len() < crate::model::MAX_PATCHES,
            None,
        );
        self.draw_button(
            surf,
            p,
            layout::patch_del_rect(),
            "Delete",
            false,
            self.hover == Some(UiTarget::PatchDel),
            self.doc.patches.len() > 1,
            None,
        );

        // Visible Patch Bank rows (up to 8)
        let vis = semantic::visible_bank_count(&self.doc);
        for row in 0..vis {
            let idx = self.doc.bank_scroll + row;
            let patch = &self.doc.patches[idx];
            let r = layout::patch_row_rect(row);
            let sel = idx == self.doc.selected;
            let hov = self.hover == Some(UiTarget::PatchRow(row));
            let (bg, border, fg, tag_fg) = if sel {
                (c(p.selection), NEON_CYAN, c(p.on_selection), c(p.on_selection))
            } else if hov {
                (mix_color(c(p.raised), c(p.accent), 18), c(p.accent), c(p.text), c(p.muted))
            } else {
                (c(p.inset), c(p.line), c(p.text), c(p.muted))
            };
            surf.fill_rounded_rect(r, 4, bg);
            surf.draw_rounded_outline(r, 4, border);
            if sel {
                surf.fill_rect(Rect::from_xywh(r.left + 2, r.top + 4, 3, r.height() - 8), NEON_CYAN);
            }

            let num_txt = format!("{:02}", idx + 1);
            let ty = r.top + (r.height() - FONT_H) / 2;
            draw_text_fit(
                surf,
                &self.font,
                Weight::Bold,
                12,
                r.left + 8,
                ty,
                20,
                &num_txt,
                tag_fg,
                r,
            );
            draw_text_fit(
                surf,
                &self.font,
                if sel { Weight::Bold } else { Weight::Regular },
                12,
                r.left + 30,
                ty,
                122,
                &patch.name,
                fg,
                r,
            );
            draw_text_right(
                surf,
                &self.font,
                Weight::Bold,
                12,
                r.right - 6,
                ty,
                34,
                patch.params.waveform.tag(),
                tag_fg,
                r,
            );
        }

        // Active Patch Name editor
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            10,
            504,
            188,
            "PATCH NAME",
            c(p.muted),
            LEFT_RAIL_RECT,
        );
        let nr = layout::patch_name_rect();
        let nfoc = self.doc.focus == FocusField::PatchName;
        surf.fill_rounded_rect(nr, 4, c(p.inset));
        surf.draw_rounded_outline(nr, 4, if nfoc { NEON_CYAN } else { c(p.line) });
        let ntxt = if nfoc {
            format!("{}_", self.doc.active_patch().name)
        } else {
            self.doc.active_patch().name.clone()
        };
        draw_text_fit(
            surf,
            &self.font,
            Weight::Regular,
            12,
            nr.left + 6,
            nr.top + (nr.height() - FONT_H) / 2,
            nr.width() - 12,
            &ntxt,
            c(p.text),
            nr,
        );
    }

    fn draw_scope_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let card = SCOPE_CARD_RECT;
        surf.fill_rounded_rect(card, 6, c(p.surface));
        surf.draw_rounded_outline(
            card,
            6,
            if self.audition.is_some() { NEON_CYAN } else { c(p.line) },
        );

        // Card header: Active Patch Name + format + live duration & peak dB
        let patch = self.doc.active_patch();
        let db = format_db_tenths(self.doc.analysis.peak_db_tenths);
        let hdr_left = format!("SCOPE: {}", patch.name);
        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            card.left + 10,
            card.top + 6,
            230,
            &hdr_left,
            c(p.text),
            card,
        );
        let stats = format!("{} ms | Peak {}", self.doc.analysis.duration_ms, db);
        draw_text_right(
            surf,
            &self.font,
            Weight::Bold,
            12,
            card.right - 10,
            card.top + 6,
            195,
            &stats,
            NEON_CYAN,
            card,
        );

        // Dark CRT oscilloscope well
        let sc = SCOPE_CANVAS_RECT;
        surf.fill_rounded_rect(sc, 4, CRT_BG);
        surf.draw_rounded_outline(sc, 4, c(p.line));

        // Gridlines: 8 vertical divisions & ±50% horizontal lines + center zero-crossing line
        let mid_y = sc.top + sc.height() / 2;
        let q1_y = sc.top + sc.height() / 4;
        let q3_y = sc.top + (sc.height() * 3) / 4;
        for div in 1..8 {
            let gx = sc.left + (sc.width() * div) / 8;
            surf.fill_rect(Rect::new(gx, sc.top + 1, gx + 1, sc.bottom - 1), CRT_GRID);
        }
        surf.fill_rect(Rect::new(sc.left + 1, q1_y, sc.right - 1, q1_y + 1), CRT_GRID);
        surf.fill_rect(Rect::new(sc.left + 1, q3_y, sc.right - 1, q3_y + 1), CRT_GRID);
        surf.fill_rect(Rect::new(sc.left + 1, mid_y, sc.right - 1, mid_y + 1), CRT_ZERO);

        // Draw ADSR stage boundary markers (Attack | Sustain | Decay)
        let env = EnvLayout::from_params(&patch.params);
        let inner_w = (sc.width() - 4).max(1);
        let inner_l = sc.left + 2;
        let half_h = (sc.height() / 2 - 5).max(8);
        if env.total_n > 0 {
            let atk_x = inner_l + ((env.atk_n * inner_w as usize) / env.total_n) as i32;
            let sus_x =
                inner_l + (((env.atk_n + env.sus_n) * inner_w as usize) / env.total_n) as i32;
            let marker_col = mix_color(CRT_BG, NEON_AMBER, 42);
            if atk_x > inner_l + 2 && atk_x < sc.right - 2 {
                surf.fill_rect(Rect::new(atk_x, sc.top + 2, atk_x + 1, sc.bottom - 2), marker_col);
            }
            if sus_x > inner_l + 2 && sus_x < sc.right - 2 {
                surf.fill_rect(Rect::new(sus_x, sc.top + 2, sus_x + 1, sc.bottom - 2), marker_col);
            }
        }

        // PCM Min/Max vertical bars in glowing neon cyan + bright inner core
        let cols = compute_scope_columns(&self.doc.pcm, inner_w as usize);
        for (i, &(lo, hi)) in cols.iter().enumerate() {
            let x = inner_l + i as i32;
            let y_top = mid_y - ((hi as i32 * half_h) / 32_767);
            let y_bot = mid_y - ((lo as i32 * half_h) / 32_767);
            let y0 = y_top.min(y_bot).clamp(sc.top + 2, sc.bottom - 3);
            let y1 = (y_top.max(y_bot) + 1).clamp(sc.top + 3, sc.bottom - 2);
            surf.fill_rect(Rect::new(x, y0, x + 1, y1), NEON_CYAN);

            // Bright core band at 55% amplitude for CRT glow depth
            let span = y1 - y0;
            if span >= 6 {
                let inset = span / 4;
                surf.fill_rect(Rect::new(x, y0 + inset, x + 1, y1 - inset), NEON_CYAN_CORE);
            }
        }

        // ADSR Envelope Overlay (upper amber trace across oscilloscope)
        let mut prev_pt: Option<(i32, i32)> = None;
        let step_px = 3usize;
        let mut x_off = 0usize;
        while x_off < inner_w as usize {
            let pm = eval_adsr_graph_permille(x_off, inner_w as usize, &patch.params);
            let py = mid_y - ((pm * half_h) / 1000);
            let px = inner_l + x_off as i32;
            if let Some((lx, ly)) = prev_pt {
                draw_line_clipped(surf, lx, ly, px, py, NEON_AMBER, sc);
                draw_line_clipped(surf, lx, ly + 1, px, py + 1, NEON_AMBER, sc);
            }
            prev_pt = Some((px, py));
            x_off += step_px;
        }
        if let Some((lx, ly)) = prev_pt {
            let last_x = inner_l + inner_w - 1;
            draw_line_clipped(surf, lx, ly, last_x, mid_y, NEON_AMBER, sc);
        }

        // Animated audition playhead sweep line
        if let Some(pm) = self.audition_progress_permille() {
            let px = inner_l + ((inner_w * pm) / 1000).clamp(0, inner_w - 1);
            surf.fill_rect(Rect::new(px, sc.top + 1, px + 2, sc.bottom - 1), NEON_ROSE);
        }

        // Scope footer telemetry
        let foot_left = format!(
            "{} smpl | ZC {} | 22.05kHz 16b",
            self.doc.analysis.sample_count, self.doc.analysis.zero_crossings
        );
        draw_text_fit(
            surf,
            &self.font,
            Weight::Regular,
            12,
            card.left + 10,
            card.bottom - 20,
            260,
            &foot_left,
            c(p.muted),
            card,
        );
        draw_text_right(
            surf,
            &self.font,
            Weight::Bold,
            12,
            card.right - 10,
            card.bottom - 20,
            160,
            "CYAN:PCM  AMBER:ADSR",
            NEON_AMBER,
            card,
        );
    }

    fn draw_spectrum_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let card = SPECTRUM_CARD_RECT;
        surf.fill_rounded_rect(card, 6, c(p.surface));
        surf.draw_rounded_outline(card, 6, c(p.line));

        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            card.left + 10,
            card.top + 6,
            130,
            "8-BAND SPECTRUM",
            c(p.text),
            card,
        );
        draw_text_right(
            surf,
            &self.font,
            Weight::Bold,
            12,
            card.right - 8,
            card.top + 6,
            56,
            "INT-DFT",
            NEON_EMERALD,
            card,
        );

        let sc = SPECTRUM_CANVAS_RECT;
        surf.fill_rounded_rect(sc, 4, CRT_BG);
        surf.draw_rounded_outline(sc, 4, c(p.line));

        // Horizontal dB guide lines inside spectrum well
        for row in 1..4 {
            let gy = sc.top + (sc.height() * row) / 4;
            surf.fill_rect(Rect::new(sc.left + 1, gy, sc.right - 1, gy + 1), CRT_GRID);
        }

        // 8 segmented LED bars
        let pad_x = 6;
        let usable_w = sc.width() - pad_x * 2;
        let slot_w = usable_w / (SPECTRUM_BANDS as i32);
        let bar_w = (slot_w - 5).max(8);
        let bar_bot = sc.bottom - 5;
        let max_h = (sc.height() - 12).max(16);
        let segments = 14i32;
        let seg_pitch = max_h / segments;
        let seg_h = (seg_pitch - 2).max(3);

        for bi in 0..SPECTRUM_BANDS {
            let energy = self.doc.analysis.bands[bi] as i32; // 0..100
            let lit_segs = ((energy * segments) + 50) / 100;
            let bx = sc.left + pad_x + (bi as i32) * slot_w + (slot_w - bar_w) / 2;

            for seg in 0..segments {
                let sy = bar_bot - (seg + 1) * seg_pitch;
                let seg_col = if seg < lit_segs {
                    if seg >= segments - 2 {
                        NEON_ROSE
                    } else if seg >= segments - 5 {
                        NEON_AMBER
                    } else if seg >= segments / 2 {
                        NEON_CYAN
                    } else {
                        NEON_EMERALD
                    }
                } else {
                    Color::rgb(17, 26, 42)
                };
                surf.fill_rect(Rect::from_xywh(bx, sy, bar_w, seg_h), seg_col);
            }

            // Crisp frequency tick label below spectrum box
            let lbl_rect = Rect::from_xywh(
                sc.left + pad_x + (bi as i32) * slot_w,
                card.bottom - 20,
                slot_w,
                16,
            );
            draw_text_centered(
                surf,
                &self.font,
                Weight::Regular,
                12,
                lbl_rect,
                BAND_LABELS[bi],
                c(p.muted),
            );
        }
    }

    fn draw_wave_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = WAVE_BAR_RECT;
        surf.fill_rounded_rect(r, 6, c(p.surface));
        surf.draw_rounded_outline(r, 6, c(p.line));

        draw_text_fit(
            surf,
            &self.font,
            Weight::Bold,
            12,
            r.left + 10,
            r.top + (r.height() - FONT_H) / 2,
            52,
            "WAVE",
            c(p.accent),
            r,
        );

        let cur_wf = self.doc.active_patch().params.waveform;
        for (i, wf) in Waveform::ALL.iter().copied().enumerate() {
            let br = layout::wave_btn_rect(i);
            let sel = cur_wf == wf;
            let hov = self.hover == Some(UiTarget::WaveformBtn(i));
            let (bg, border, fg, glyph_col) = if sel {
                (c(p.selection), NEON_CYAN, c(p.on_selection), c(p.on_selection))
            } else if hov {
                (mix_color(c(p.raised), NEON_CYAN, 20), NEON_CYAN, c(p.text), NEON_CYAN)
            } else {
                (c(p.raised), c(p.line), c(p.text), c(p.accent))
            };
            surf.fill_rounded_rect(br, 4, bg);
            surf.draw_rounded_outline(br, 4, border);

            draw_wave_glyph(surf, wf, br.left + 6, br.top + 8, glyph_col, br);
            let lbl_clip = Rect::new(br.left + 24, br.top, br.right - 4, br.bottom);
            draw_text_fit(
                surf,
                &self.font,
                Weight::Bold,
                12,
                lbl_clip.left,
                br.top + (br.height() - FONT_H) / 2,
                lbl_clip.width(),
                wf.label(),
                fg,
                lbl_clip,
            );
        }
    }

    fn draw_param_deck(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let params = self.doc.active_patch().params;

        for g in 0..3 {
            let card = layout::param_card_rect(g);
            let accent = GROUP_ACCENTS[g];
            surf.fill_rounded_rect(card, 6, c(p.surface));
            surf.draw_rounded_outline(card, 6, c(p.line));
            // Colored header bar accent
            surf.fill_rect(Rect::from_xywh(card.left + 6, card.top + 2, card.width() - 12, 2), accent);
            draw_text_fit(
                surf,
                &self.font,
                Weight::Bold,
                12,
                card.left + 10,
                card.top + 8,
                card.width() - 20,
                GROUP_TITLES[g],
                accent,
                card,
            );
        }

        for param in ParamId::ALL {
            let card = layout::param_card_rect(param.group());
            let accent = GROUP_ACCENTS[param.group()];
            let row_y = layout::param_row_top(param);
            let val_str = param.format_value(&params);

            // Parameter label (left) and formatted value (right)
            draw_text_fit(
                surf,
                &self.font,
                Weight::Regular,
                12,
                card.left + 10,
                row_y,
                118,
                param.label(),
                c(p.text),
                card,
            );
            draw_text_right(
                surf,
                &self.font,
                Weight::Bold,
                12,
                card.right - 10,
                row_y,
                78,
                &val_str,
                accent,
                card,
            );

            // `-` stepper
            let cur = param.get(&params);
            let dec_r = layout::param_dec_rect(param);
            self.draw_button(
                surf,
                p,
                dec_r,
                "-",
                false,
                self.hover == Some(UiTarget::ParamDec(param)),
                cur > param.min(),
                None,
            );

            // Interactive slider bar
            let sr = layout::param_slider_rect(param);
            let active_drag = self.dragging_slider == Some(param);
            let hov = self.hover == Some(UiTarget::ParamSlider(param)) || active_drag;
            surf.fill_rounded_rect(sr, 4, c(p.inset));
            surf.draw_rounded_outline(sr, 4, if hov { accent } else { c(p.line) });

            let pm = param.permille(&params);
            let track_l = sr.left + 4;
            let track_w = (sr.width() - 8).max(1);
            let track_y = sr.top + 9;
            let track_h = 6;
            surf.fill_rounded_rect(
                Rect::from_xywh(track_l, track_y, track_w, track_h),
                3,
                mix_color(c(p.inset), c(p.line), 55),
            );

            // Fill bar (centered for bipolar parameters FreqSlide & ArpStep!)
            if param == ParamId::FreqSlide || param == ParamId::ArpStep {
                let mid_x = track_l + track_w / 2;
                let knob_x = track_l + ((track_w * pm) / 1000).clamp(0, track_w);
                let (fl, fr) = if knob_x < mid_x { (knob_x, mid_x) } else { (mid_x, knob_x) };
                if fr > fl {
                    surf.fill_rounded_rect(Rect::new(fl, track_y, fr, track_y + track_h), 2, accent);
                }
                // Zero tick mark
                surf.fill_rect(Rect::from_xywh(mid_x, sr.top + 4, 1, sr.height() - 8), c(p.muted));
            } else {
                let fill_w = ((track_w * pm) / 1000).clamp(0, track_w);
                if fill_w > 0 {
                    surf.fill_rounded_rect(
                        Rect::from_xywh(track_l, track_y, fill_w, track_h),
                        3,
                        accent,
                    );
                }
            }

            // Crisp thumb cap
            let thumb_x = (track_l + ((track_w * pm) / 1000) - 4).clamp(sr.left + 2, sr.right - 10);
            let thumb_r = Rect::from_xywh(thumb_x, sr.top + 4, 8, sr.height() - 8);
            surf.fill_rounded_rect(thumb_r, 3, if hov { Color::rgb(255, 255, 255) } else { c(p.text) });
            surf.draw_rounded_outline(thumb_r, 3, accent);

            // `+` stepper
            let inc_r = layout::param_inc_rect(param);
            self.draw_button(
                surf,
                p,
                inc_r,
                "+",
                false,
                self.hover == Some(UiTarget::ParamInc(param)),
                cur < param.max(),
                None,
            );
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let patch = self.doc.active_patch();
        let line = format!(
            "Patch {}/{}: {} ({}) | {} Hz | Space:Audition  1-5:Wave  M:Mutate  Ctrl+E:WAV | {}",
            self.doc.selected + 1,
            self.doc.patches.len(),
            patch.name,
            patch.params.waveform.tag(),
            patch.params.base_freq_hz,
            self.doc.status
        );
        draw_text_fit(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + 5,
            STATUS_RECT.width() - 16,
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
        "RetroSFX",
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
                UiEvent::Disconnected => {
                    app.stop_audition();
                    return 0;
                }
                UiEvent::CloseRequest(_) => {
                    app.stop_audition();
                    app.log_exit(&mut client, win.wid, "close_request");
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                        app.dragging_slider = None;
                    }
                    redraw = true;
                    publish_sem = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.stop_audition();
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
                    let prev_aud = app.doc.audition_count;
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let ts = now_ms();
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("retrosfx"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        ts,
                        Some(&pre_tree),
                        |nid, action| {
                            let a = &mut *app;
                            semantic::handle_semantic_act(&mut a.doc, &mut a.fs, nid, action)
                        },
                    );
                    let inner_logs =
                        core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &inner_logs);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        if app.doc.audition_count != prev_aud {
                            // Non-blocking audio trigger without double-incrementing audition_count
                            app.stop_audition();
                            let dur_ms = app.doc.analysis.duration_ms.clamp(120, 3_000) as u64;
                            let mut audio_out = OptionalAudioOut::open(SAMPLE_RATE);
                            let mut pcm_sent = 0usize;
                            if let Some(ref mut ao) = audio_out {
                                if let Some(n) = ao.write_mono_chunk(&app.doc.pcm, 0) {
                                    pcm_sent = n;
                                } else if let Some(dead) = audio_out.take() {
                                    dead.close();
                                }
                            }
                            app.audition = Some(AuditionState {
                                start_ns: syscall::clock_ns(),
                                duration_ns: dur_ms * 1_000_000,
                                audio_out,
                                pcm_sent,
                            });
                        }
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.stop_audition();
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
                                semantic::visible_bank_count(&app.doc),
                            );
                            if let Some(target) = hit {
                                app.handle_click(target, p.x);
                                redraw = true;
                                publish_sem = true;
                            } else {
                                app.doc.focus = FocusField::None;
                                redraw = true;
                                publish_sem = true;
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
                        } else if let Some(param) = app.dragging_slider {
                            let val = layout::slider_x_to_value(param, p.x);
                            if app.doc.set_param(param, val, false) {
                                redraw = true;
                            }
                        } else {
                            let nh = layout::hit_ui(
                                p.x,
                                p.y,
                                semantic::visible_bank_count(&app.doc),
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
                        if let Some(param) = app.dragging_slider.take() {
                            let val_s = param.format_value(&app.doc.active_patch().params);
                            app.doc.sem_log.log_human(
                                now_ms(),
                                semantic::NID_PARAM_VAL_BASE + param.index() as u32,
                                "slider.drag",
                                param.label(),
                                &val_s,
                            );
                            redraw = true;
                            publish_sem = true;
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        let hit = layout::hit_ui(p.x, p.y, semantic::visible_bank_count(&app.doc));
                        let ts = now_ms();
                        match hit {
                            Some(UiTarget::ParamSlider(param))
                            | Some(UiTarget::ParamDec(param))
                            | Some(UiTarget::ParamInc(param)) => {
                                let dir = if p.wheel > 0 { 1 } else { -1 };
                                if app.doc.step_param(param, dir) {
                                    let val_s = param.format_value(&app.doc.active_patch().params);
                                    app.doc.sem_log.log_human(
                                        ts,
                                        semantic::NID_PARAM_VAL_BASE + param.index() as u32,
                                        "wheel.adjust",
                                        param.label(),
                                        &val_s,
                                    );
                                    redraw = true;
                                    publish_sem = true;
                                }
                            }
                            _ if LEFT_RAIL_RECT.contains_point(p.x, p.y) => {
                                let max_scroll = app.doc.patches.len().saturating_sub(BANK_VISIBLE_ROWS);
                                if p.wheel < 0 && app.doc.bank_scroll < max_scroll {
                                    app.doc.bank_scroll += 1;
                                    let off = app.doc.bank_scroll;
                                    app.doc.sem_log.log_human(
                                        ts,
                                        semantic::NID_BANK_LIST,
                                        "wheel.scroll",
                                        "SFX Patch Bank",
                                        &format!("offset={off}"),
                                    );
                                    redraw = true;
                                    publish_sem = true;
                                } else if p.wheel > 0 && app.doc.bank_scroll > 0 {
                                    app.doc.bank_scroll -= 1;
                                    let off = app.doc.bank_scroll;
                                    app.doc.sem_log.log_human(
                                        ts,
                                        semantic::NID_BANK_LIST,
                                        "wheel.scroll",
                                        "SFX Patch Bank",
                                        &format!("offset={off}"),
                                    );
                                    redraw = true;
                                    publish_sem = true;
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if app.step_audition() {
            redraw = true;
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
            app.stop_audition();
            return 0;
        }

        let wait_res = if app.audition.is_some() {
            client.wait_next(&[], 16_000_000).map(|_| ())
        } else {
            client.wait_forever()
        };
        if wait_res.is_err() {
            app.stop_audition();
            return 0;
        }
    }
}
