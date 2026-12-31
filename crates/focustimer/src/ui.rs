//! FocusTimer — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, glowing circular Pomodoro progress ring rendered with
//! integer sin/cos & atan2 LUTs, 12-week emerald focus heatmap, 7-day bar breakdown,
//! multi-project horizontal bars, measured-width zero-overflow typography, and
//! zero-CPU idle when paused.

use alloc::{boxed::Box, format, string::String};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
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
    VK_DELETE, VK_ESCAPE, VK_RETURN, VK_SPACE, WS_VISIBLE,
};

use crate::engine::{
    now_ms, FocusDoc, CSV_EXPORT_PATH, HISTORY_JSON_PATH, MD_EXPORT_PATH, PDF_EXPORT_PATH,
};
use crate::export;
use crate::layout::{
    self, UiTarget, GOAL_CARD_RECT, HEATMAP_CARD_RECT, POMO_CARD_RECT, PROJECTS_CARD_RECT,
    RING_CX, RING_CY, RING_R_IN, RING_R_OUT, RING_R_TICK, SESSIONS_CARD_RECT, STATUS_RECT,
    TOOLBAR_RECT, VISIBLE_SESSION_ROWS, WEEKBAR_CARD_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::math;
use crate::model::{
    date_for_day, format_hours_mins, format_hours_tenth, format_mmss, heatmap_level,
    weekday_name, weekday_short, FocusField, TimerMode, HEATMAP_DAYS, HEATMAP_WEEKS,
    MAX_DAILY_GOAL, MAX_DURATION_SECS, MIN_DAILY_GOAL, MIN_DURATION_SECS, PROJECTS,
    PROJECT_COUNT, TODAY_IDX,
};
use crate::semantic;

const ONE_SEC_NS: u64 = 1_000_000_000;

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn lerp_color(a: Color, b: Color, t: u8) -> Color {
    Color::rgb(
        math::lerp_u8(a.r, b.r, t),
        math::lerp_u8(a.g, b.g, t),
        math::lerp_u8(a.b, b.b, t),
    )
}

/// 5-level GitHub-style emerald palette for the 12-week focus heatmap (index 0 uses theme inset).
fn heatmap_color(level: u8, inset: Color) -> Color {
    match level {
        0 => inset,
        1 => Color::rgb(14, 78, 52),
        2 => Color::rgb(16, 128, 78),
        3 => Color::rgb(26, 185, 114),
        _ => Color::rgb(52, 232, 158),
    }
}

/// Measure and cleanly truncate `text` with `"..."` so it NEVER overflows `max_w` pixels.
fn truncate_to_width(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let dots = "...";
    let dots_w = fonts::text_width(weight, px, dots);
    if dots_w >= max_w {
        let mut out = String::new();
        for ch in text.chars() {
            let mut next = out.clone();
            next.push(ch);
            if fonts::text_width(weight, px, &next) > max_w {
                break;
            }
            out = next;
        }
        return out;
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut cand = out.clone();
        cand.push(ch);
        if fonts::text_width(weight, px, &cand) + dots_w > max_w {
            break;
        }
        out = cand;
    }
    out.push_str(dots);
    out
}

pub struct App {
    doc: FocusDoc,
    fs: NativeFs,
    font: Font8x16<'static>,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    next_tick_ns: u64,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        let now = syscall::clock_ns();
        Self {
            doc: FocusDoc::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            next_tick_ns: now.saturating_add(ONE_SEC_NS),
            semantic_hash: 0,
        }
    }

    fn arm_tick_timer(&mut self) {
        self.next_tick_ns = syscall::clock_ns().saturating_add(ONE_SEC_NS);
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let vis = self.doc.visible_session_entries().len();
        match layout::hit_ui(x, y, vis) {
            Some(UiTarget::TaskInput) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn handle_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        let was_running = self.doc.running;
        match target {
            UiTarget::SaveHistory => {
                if let Err(e) = export::save_history_json(&mut self.doc, &mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, semantic::NID_SAVE, "save.json", HISTORY_JSON_PATH, &e);
                } else {
                    self.doc.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "save.json",
                        HISTORY_JSON_PATH,
                        "ok",
                    );
                }
            }
            UiTarget::LoadHistory => {
                if let Err(e) = export::load_history_json(&mut self.doc, &mut self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                    self.doc
                        .sem_log
                        .log_error(ts, semantic::NID_LOAD, "load.json", HISTORY_JSON_PATH, &e);
                } else {
                    self.doc.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "load.json",
                        HISTORY_JSON_PATH,
                        "ok",
                    );
                }
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_DEMO, "click", "Reload Demo", "ok");
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_UNDO, "click", "Undo", "ok");
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_REDO, "click", "Redo", "ok");
            }
            UiTarget::QuickLog15 => {
                self.doc.quick_log(15);
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_QUICK_15, "click", "Quick Log", "+15m");
            }
            UiTarget::QuickLog25 => {
                self.doc.quick_log(25);
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_QUICK_25, "click", "Quick Log", "+25m");
            }
            UiTarget::ExportCsv => {
                if let Err(e) = export::save_timesheet_csv(&mut self.doc, &mut self.fs) {
                    self.doc.status = format!("CSV export failed: {e}");
                    self.doc.sem_log.log_error(
                        ts,
                        semantic::NID_EXPORT_CSV,
                        "export.csv",
                        CSV_EXPORT_PATH,
                        &e,
                    );
                } else {
                    self.doc.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "export.csv",
                        CSV_EXPORT_PATH,
                        "ok",
                    );
                }
            }
            UiTarget::ExportMd => {
                if let Err(e) = export::save_weekly_markdown(&mut self.doc, &mut self.fs) {
                    self.doc.status = format!("Markdown export failed: {e}");
                    self.doc.sem_log.log_error(
                        ts,
                        semantic::NID_EXPORT_MD,
                        "export.md",
                        MD_EXPORT_PATH,
                        &e,
                    );
                } else {
                    self.doc.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "export.md",
                        MD_EXPORT_PATH,
                        "ok",
                    );
                }
            }
            UiTarget::ExportPdf => {
                if let Err(e) = export::save_summary_pdf(&mut self.doc, &mut self.fs) {
                    self.doc.status = format!("PDF export failed: {e}");
                    self.doc.sem_log.log_error(
                        ts,
                        semantic::NID_EXPORT_PDF,
                        "export.pdf",
                        PDF_EXPORT_PATH,
                        &e,
                    );
                } else {
                    self.doc.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "export.pdf",
                        PDF_EXPORT_PATH,
                        "ok",
                    );
                }
            }
            UiTarget::ModeTab(i) => {
                let m = TimerMode::from_index(i);
                self.doc.set_mode(m);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_MODE_BASE + i as u32,
                    "tab",
                    m.label(),
                    "select",
                );
            }
            UiTarget::DurMinus => {
                self.doc.adjust_duration_minutes(-5);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_DUR_MINUS,
                    "adjust",
                    "Duration",
                    &format!("{}m", self.doc.duration_secs / 60),
                );
            }
            UiTarget::StartPause => {
                self.doc.toggle_running();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_START_PAUSE,
                    "click",
                    "Start/Pause",
                    if self.doc.running { "running" } else { "paused" },
                );
            }
            UiTarget::ResetTimer => {
                self.doc.reset_timer();
                self.doc
                    .sem_log
                    .log_human(ts, semantic::NID_RESET, "click", "Reset", "ok");
            }
            UiTarget::DurPlus => {
                self.doc.adjust_duration_minutes(5);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_DUR_PLUS,
                    "adjust",
                    "Duration",
                    &format!("{}m", self.doc.duration_secs / 60),
                );
            }
            UiTarget::CompleteLog => {
                self.doc.complete_and_log();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_COMPLETE_LOG,
                    "click",
                    "Complete & Log",
                    "logged",
                );
            }
            UiTarget::TaskInput => {
                self.doc.focus = FocusField::TaskNote;
                self.doc.status = String::from("Editing task note — Enter or Esc to finish");
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_TASK_INPUT,
                    "focus",
                    "Task Note",
                    "editing",
                );
            }
            UiTarget::GoalMinus => {
                self.doc.adjust_daily_goal(-1);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_GOAL_MINUS,
                    "adjust",
                    "Daily Goal",
                    &format!("{}", self.doc.daily_goal),
                );
            }
            UiTarget::GoalPlus => {
                self.doc.adjust_daily_goal(1);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_GOAL_PLUS,
                    "adjust",
                    "Daily Goal",
                    &format!("{}", self.doc.daily_goal),
                );
            }
            UiTarget::HeatmapDay(day) => {
                self.doc.focus = FocusField::None;
                self.doc.select_day(day);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_HEATMAP_WK_BASE + (day / 7) as u32,
                    "select",
                    "Heatmap Day",
                    &format!("day={day}"),
                );
            }
            UiTarget::WeekBar(offset) => {
                self.doc.focus = FocusField::None;
                self.doc.select_day(HEATMAP_DAYS - 7 + offset);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_WEEKBAR_BASE + offset as u32,
                    "select",
                    "Week Bar",
                    &format!("offset={offset}"),
                );
            }
            UiTarget::ProjectRow(idx) => {
                self.doc.select_project(idx);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_PROJECT_BASE + idx as u32,
                    "select",
                    PROJECTS[idx].short_name,
                    "active",
                );
            }
            UiTarget::SessPrev => {
                self.doc.scroll_sessions(-1);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_SESS_PREV,
                    "scroll",
                    "Recent Sessions",
                    "up",
                );
            }
            UiTarget::SessNext => {
                self.doc.scroll_sessions(1);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_SESS_NEXT,
                    "scroll",
                    "Recent Sessions",
                    "down",
                );
            }
            UiTarget::DelLast => {
                self.doc.delete_last_session();
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_DEL_LAST,
                    "click",
                    "Delete Last",
                    "ok",
                );
            }
            UiTarget::SessionRow(vis_row) => {
                self.doc.focus = FocusField::None;
                self.doc.select_visible_session(vis_row);
                self.doc.sem_log.log_human(
                    ts,
                    semantic::NID_SESS_ROW_BASE + vis_row as u32,
                    "select",
                    "Session Row",
                    &format!("row={vis_row}"),
                );
            }
        }
        if self.doc.running && !was_running {
            self.arm_tick_timer();
        }
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.doc.sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "focustimer",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;

        // Task note editor input mode
        if self.doc.focus == FocusField::TaskNote && !ctrl {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    self.doc.focus = FocusField::None;
                    self.doc.status = format!("Task note saved: {}", self.doc.task_note);
                    return true;
                }
                VK_BACK => {
                    self.doc.task_note.pop();
                    self.doc.dirty = true;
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
                        if self.doc.task_note.len() + ch.len_utf8() <= 72 {
                            self.doc.task_note.push(ch);
                            self.doc.dirty = true;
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
                    b'z' => return self.doc.undo(),
                    b'y' => return self.doc.redo(),
                    b's' => {
                        if let Err(e) = export::save_history_json(&mut self.doc, &mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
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
                let was_running = self.doc.running;
                self.doc.toggle_running();
                if self.doc.running && !was_running {
                    self.arm_tick_timer();
                }
                return true;
            }
            VK_RETURN => {
                self.doc.complete_and_log();
                return true;
            }
            VK_DELETE | VK_BACK => {
                return self.doc.delete_last_session();
            }
            VK_ESCAPE => {
                self.doc.focus = FocusField::None;
                return true;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b.to_ascii_lowercase() {
                b'r' => {
                    self.doc.reset_timer();
                    return true;
                }
                b'1' => {
                    self.doc.set_mode(TimerMode::Focus);
                    return true;
                }
                b'2' => {
                    self.doc.set_mode(TimerMode::DeepWork);
                    return true;
                }
                b'3' => {
                    self.doc.set_mode(TimerMode::ShortBreak);
                    return true;
                }
                b'4' => {
                    self.doc.set_mode(TimerMode::LongBreak);
                    return true;
                }
                b'-' => {
                    self.doc.adjust_duration_minutes(-5);
                    return true;
                }
                b'+' | b'=' => {
                    self.doc.adjust_duration_minutes(5);
                    return true;
                }
                b'[' => {
                    self.doc.adjust_daily_goal(-1);
                    return true;
                }
                b']' => {
                    self.doc.adjust_daily_goal(1);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    // ========================================================================
    // Measured Text Drawing Helpers (Zero Overflow Guarantee)
    // ========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_text_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        x: i32,
        y: i32,
        max_w: i32,
        text: &str,
        ink: Color,
        clip: Rect,
    ) {
        let fitted = truncate_to_width(weight, px, text, max_w);
        if fitted.is_empty() {
            return;
        }
        let clipped = Rect::new(x, clip.top, (x + max_w).min(clip.right), clip.bottom).intersect(clip);
        if !clipped.is_empty() {
            fonts::draw_text(surf, &self.font, weight, px, x, y, &fitted, ink, clipped);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_centered_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        rect: Rect,
        text: &str,
        ink: Color,
    ) {
        let max_w = (rect.width() - 6).max(4);
        let fitted = truncate_to_width(weight, px, text, max_w);
        if fitted.is_empty() {
            return;
        }
        let tw = fonts::text_width(weight, px, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(3);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, weight, px, tx, ty, &fitted, ink, rect);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_right_fit(
        &self,
        surf: &mut SurfaceMut<'_>,
        weight: Weight,
        px: u16,
        left_limit: i32,
        right_edge: i32,
        y: i32,
        text: &str,
        ink: Color,
        clip: Rect,
    ) {
        let max_w = (right_edge - left_limit).max(4);
        let fitted = truncate_to_width(weight, px, text, max_w);
        if fitted.is_empty() {
            return;
        }
        let tw = fonts::text_width(weight, px, &fitted);
        let tx = (right_edge - tw).max(left_limit);
        fonts::draw_text(surf, &self.font, weight, px, tx, y, &fitted, ink, clip);
    }

    // ========================================================================
    // Rendering
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.running {
            format!(
                "FocusTimer - {} [{}] · {}",
                format_mmss(self.doc.remaining_secs),
                self.doc.mode.label(),
                PROJECTS[self.doc.active_project].name
            )
        } else if self.doc.dirty {
            String::from("FocusTimer - Pomodoro Workstation & 12-Week Focus Heatmap *")
        } else {
            String::from("FocusTimer - Pomodoro Workstation & 12-Week Focus Heatmap")
        };
        widgets::draw_window_frame_themed(&mut surf, &self.font, &title, win.active, true, appearance);

        // Deep-focus canvas backdrop inside client area
        let client_bg = Rect::new(1, layout::TITLEBAR_H, WIN_W - 1, WIN_H - 1);
        surf.fill_rect(client_bg, c(p.inset));

        self.draw_toolbar(&mut surf, p);
        self.draw_pomodoro_card(&mut surf, p);
        self.draw_daily_goal_card(&mut surf, p);
        self.draw_kpi_cards(&mut surf, p);
        self.draw_heatmap_card(&mut surf, p);
        self.draw_weekbar_card(&mut surf, p);
        self.draw_projects_card(&mut surf, p);
        self.draw_sessions_card(&mut surf, p);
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
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        self.draw_text_centered_fit(surf, Weight::Regular, 12, rect, label, ink);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_accent_button(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        base_col: Color,
        hovered: bool,
        outlined_only: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bright = lerp_color(base_col, Color::rgb(255, 255, 255), 36);
        if outlined_only {
            let bg = if hovered {
                lerp_color(c(p.raised), base_col, 64)
            } else {
                lerp_color(c(p.surface), base_col, 30)
            };
            surf.fill_rounded_rect(rect, 6, bg);
            surf.draw_rounded_outline(rect, 6, if hovered { bright } else { base_col });
            self.draw_text_centered_fit(surf, Weight::Bold, 12, rect, label, c(p.text));
        } else {
            let bg = if hovered { bright } else { base_col };
            surf.fill_rounded_rect(rect, 6, bg);
            surf.draw_rounded_outline(rect, 6, bright);
            self.draw_text_centered_fit(
                surf,
                Weight::Bold,
                13,
                rect,
                label,
                Color::rgb(255, 255, 255),
            );
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(TOOLBAR_RECT.left, TOOLBAR_RECT.bottom - 1, TOOLBAR_RECT.right, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(surf, layout::save_btn_rect(), "Save", false, true, self.hover == Some(UiTarget::SaveHistory), p);
        self.draw_pill(surf, layout::load_btn_rect(), "Load", false, true, self.hover == Some(UiTarget::LoadHistory), p);
        self.draw_pill(surf, layout::demo_btn_rect(), "Demo", false, true, self.hover == Some(UiTarget::ReloadDemo), p);

        for sep_x in [198, 328, 458] {
            surf.fill_rect(Rect::from_xywh(sep_x, 40, 1, 20), c(p.line));
        }

        self.draw_pill(surf, layout::undo_btn_rect(), "Undo", false, self.doc.can_undo(), self.hover == Some(UiTarget::Undo), p);
        self.draw_pill(surf, layout::redo_btn_rect(), "Redo", false, self.doc.can_redo(), self.hover == Some(UiTarget::Redo), p);

        let emerald_dark = Color::rgb(16, 138, 96);
        self.draw_accent_button(
            surf,
            layout::quick_15_rect(),
            "+15m",
            emerald_dark,
            self.hover == Some(UiTarget::QuickLog15),
            true,
            p,
        );
        self.draw_accent_button(
            surf,
            layout::quick_25_rect(),
            "+25m",
            emerald_dark,
            self.hover == Some(UiTarget::QuickLog25),
            true,
            p,
        );

        self.draw_accent_button(
            surf,
            layout::export_csv_rect(),
            "CSV",
            Color::rgb(2, 132, 199),
            self.hover == Some(UiTarget::ExportCsv),
            true,
            p,
        );
        self.draw_accent_button(
            surf,
            layout::export_md_rect(),
            "MD",
            Color::rgb(124, 58, 237),
            self.hover == Some(UiTarget::ExportMd),
            true,
            p,
        );
        self.draw_accent_button(
            surf,
            layout::export_pdf_rect(),
            "PDF",
            Color::rgb(217, 119, 6),
            self.hover == Some(UiTarget::ExportPdf),
            true,
            p,
        );

        // Right-aligned live Streak & Goal pill
        let hr = layout::header_streak_rect();
        let pill_bg = lerp_color(c(p.inset), Color::rgb(16, 185, 129), 26);
        surf.fill_rounded_rect(hr, 6, pill_bg);
        surf.draw_rounded_outline(hr, 6, Color::rgb(16, 148, 102));
        let badge = format!(
            "Streak {}d  ·  Goal {}/{}",
            self.doc.current_streak(),
            self.doc.today_focus_sessions(),
            self.doc.daily_goal
        );
        self.draw_text_centered_fit(surf, Weight::Bold, 12, hr, &badge, Color::rgb(110, 231, 183));
    }

    /// Pure-integer glowing circular Pomodoro progress ring using `math::SIN_LUT_1024`
    /// and `math::ATAN_LUT_DEG10` (sub-pixel 1/16px radial AA + outer/inner halo glow + rounded caps).
    fn draw_pomodoro_ring(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let cx = RING_CX;
        let cy = RING_CY;
        let r_in = RING_R_IN;
        let r_out = RING_R_OUT;
        let r_mid = (r_in + r_out) / 2;
        let rin16 = r_in * 16;
        let rout16 = r_out * 16;
        let cap_r = (r_out - r_in) / 2;

        let mode_col = c(self.doc.mode.accent_rgb());
        let tip_col = lerp_color(mode_col, Color::rgb(180, 255, 230), 96);
        let glow_col = lerp_color(mode_col, Color::rgb(110, 231, 183), 48);
        let track_col = lerp_color(c(p.inset), c(p.line), 95);
        let inner_well = lerp_color(c(p.inset), c(p.surface), 90);

        // Subtle serene dark well behind the timer digits
        surf.fill_circle(cx, cy, r_in - 2, inner_well, POMO_CARD_RECT);

        // 60 outer bezel ticks (every 5th tick slightly brighter) via integer SIN/COS LUT
        for i in 0..60 {
            let deg10 = i * 60;
            let (s, co) = math::sin_cos_deg10(deg10);
            let major = i % 5 == 0;
            let r0 = if major { RING_R_TICK - 3 } else { RING_R_TICK - 1 };
            let r1 = if major { RING_R_TICK + 2 } else { RING_R_TICK + 1 };
            let tick_col = if major { c(p.muted) } else { c(p.line) };
            for r in r0..=r1 {
                let px = cx + (r * s) / 1024;
                let py = cy - (r * co) / 1024;
                surf.blend_pixel(px, py, tick_col, if major { 170 } else { 95 });
            }
        }

        let sweep_deg10 = ((self.doc.ring_remaining_permille() as i32) * 3600 + 500) / 1000;
        let bound = r_out + 10;
        let min_d2 = (r_in - 10) as i64 * (r_in - 10) as i64;
        let max_d2 = bound as i64 * bound as i64;

        for py in (cy - bound)..=(cy + bound) {
            let dy = py - cy;
            let dy2 = (dy as i64) * (dy as i64);
            for px in (cx - bound)..=(cx + bound) {
                let dx = px - cx;
                let d2 = (dx as i64) * (dx as i64) + dy2;
                if d2 < min_d2 || d2 > max_d2 {
                    continue;
                }
                let dist16 = math::isqrt_u64((d2 as u64) << 8) as i32;

                // 1) Base 360-degree track ring with smooth 1px AA edges
                if dist16 >= rin16 - 16 && dist16 <= rout16 + 16 {
                    let cov = if dist16 < rin16 {
                        ((dist16 - (rin16 - 16)) * 255 / 16).clamp(0, 255) as u8
                    } else if dist16 > rout16 {
                        (((rout16 + 16) - dist16) * 255 / 16).clamp(0, 255) as u8
                    } else {
                        255
                    };
                    if cov > 0 {
                        surf.blend_pixel(px, py, track_col, cov);
                    }
                }

                // 2) Active progress arc + radial glow halo
                if sweep_deg10 > 0 {
                    let ang = math::clockwise_angle_deg10(dx, dy);
                    if ang <= sweep_deg10 {
                        // Radial glow outside & inside the glowing ring (±9px)
                        let halo_dist16 = if dist16 < rin16 {
                            rin16 - dist16
                        } else if dist16 > rout16 {
                            dist16 - rout16
                        } else {
                            0
                        };
                        if halo_dist16 > 0 && halo_dist16 < 144 {
                            let inv = 144 - halo_dist16;
                            let glow_a = ((inv * inv * 68) / (144 * 144)).clamp(0, 72) as u8;
                            if glow_a > 0 {
                                surf.blend_pixel(px, py, glow_col, glow_a);
                            }
                        }

                        // Main glowing arc body with smooth anti-aliased edges
                        if dist16 >= rin16 - 16 && dist16 <= rout16 + 16 {
                            let cov = if dist16 < rin16 {
                                ((dist16 - (rin16 - 16)) * 255 / 16).clamp(0, 255) as u8
                            } else if dist16 > rout16 {
                                (((rout16 + 16) - dist16) * 255 / 16).clamp(0, 255) as u8
                            } else {
                                255
                            };
                            if cov > 0 {
                                let grad_t = ((ang * 255) / sweep_deg10.max(1)).clamp(0, 255) as u8;
                                let seg_col = lerp_color(mode_col, tip_col, grad_t);
                                surf.blend_pixel(px, py, seg_col, cov);
                            }
                        }
                    }
                }
            }
        }

        // Rounded start cap (12 o'clock) & glowing leading tip orb
        if sweep_deg10 > 0 {
            let sx = cx;
            let sy = cy - r_mid;
            surf.fill_circle(sx, sy, cap_r, mode_col, POMO_CARD_RECT);

            let (s, co) = math::sin_cos_deg10(sweep_deg10);
            let tx = cx + (r_mid * s) / 1024;
            let ty = cy - (r_mid * co) / 1024;
            // Soft outer bloom around leading tip
            for oy in -10..=10 {
                for ox in -10..=10 {
                    let d2 = ox * ox + oy * oy;
                    if d2 <= 100 {
                        let a = ((100 - d2) * 95 / 100) as u8;
                        surf.blend_pixel(tx + ox, ty + oy, tip_col, a);
                    }
                }
            }
            surf.fill_circle(tx, ty, cap_r, tip_col, POMO_CARD_RECT);
            surf.fill_circle(tx, ty, (cap_r - 3).max(2), Color::rgb(240, 255, 248), POMO_CARD_RECT);
        }

        // Centered typography inside the ring (strictly measured, zero overflow)
        let mode_rect = Rect::from_xywh(cx - 56, cy - 46, 112, 18);
        self.draw_text_centered_fit(
            surf,
            Weight::Bold,
            12,
            mode_rect,
            self.doc.mode.label(),
            tip_col,
        );

        let mmss = format_mmss(self.doc.remaining_secs);
        let tw = fonts::text_width(Weight::Bold, 24, &mmss);
        let time_clip = Rect::from_xywh(cx - 60, cy - 26, 120, 32);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            24,
            cx - tw / 2,
            cy - 18,
            &mmss,
            c(p.text),
            time_clip,
        );

        let sub = format!(
            "/ {}  ·  {}%",
            format_mmss(self.doc.duration_secs),
            self.doc.ring_elapsed_pct()
        );
        let sub_rect = Rect::from_xywh(cx - 56, cy + 9, 112, 16);
        self.draw_text_centered_fit(surf, Weight::Regular, 12, sub_rect, &sub, c(p.muted));

        // Status pill inside lower ring ("RUNNING" or "PAUSED")
        let st_pill = Rect::from_xywh(cx - 36, cy + 29, 72, 18);
        let (st_bg, st_bd, st_fg, st_txt) = if self.doc.running {
            (
                lerp_color(c(p.inset), mode_col, 55),
                mode_col,
                Color::rgb(236, 253, 245),
                "RUNNING",
            )
        } else {
            (
                lerp_color(c(p.inset), c(p.raised), 120),
                c(p.line),
                c(p.muted),
                "PAUSED",
            )
        };
        surf.fill_rounded_rect(st_pill, 9, st_bg);
        surf.draw_rounded_outline(st_pill, 9, st_bd);
        self.draw_text_centered_fit(surf, Weight::Bold, 12, st_pill, st_txt, st_fg);
    }

    fn draw_pomodoro_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(POMO_CARD_RECT, 8, c(p.surface));
        surf.draw_rounded_outline(POMO_CARD_RECT, 8, c(p.line));

        // 4 Pomodoro Mode Tabs
        for (i, mode) in TimerMode::ALL.iter().copied().enumerate() {
            let r = layout::mode_tab_rect(i);
            let active = self.doc.mode == mode;
            let hovered = self.hover == Some(UiTarget::ModeTab(i));
            let mcol = c(mode.accent_rgb());
            let bg = if active {
                lerp_color(c(p.raised), mcol, 68)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.inset)
            };
            let border = if active {
                mcol
            } else if hovered {
                c(p.accent)
            } else {
                c(p.line)
            };
            let fg = if active { Color::rgb(255, 255, 255) } else { c(p.text) };
            surf.fill_rounded_rect(r, 5, bg);
            surf.draw_rounded_outline(r, 5, border);
            self.draw_text_centered_fit(surf, if active { Weight::Bold } else { Weight::Regular }, 12, r, mode.tab_label(), fg);
        }

        // Glowing circular Pomodoro progress ring
        self.draw_pomodoro_ring(surf, p);

        // Transport row 1: -5m | Start/Pause | Reset | +5m
        self.draw_pill(
            surf,
            layout::dur_minus_rect(),
            "-5m",
            false,
            self.doc.duration_secs > MIN_DURATION_SECS,
            self.hover == Some(UiTarget::DurMinus),
            p,
        );
        let sp_col = if self.doc.running {
            Color::rgb(217, 119, 6)
        } else {
            c(self.doc.mode.accent_rgb())
        };
        let sp_lbl = if self.doc.running {
            "Pause (Space)"
        } else {
            "Start (Space)"
        };
        self.draw_accent_button(
            surf,
            layout::start_pause_rect(),
            sp_lbl,
            sp_col,
            self.hover == Some(UiTarget::StartPause),
            false,
            p,
        );
        self.draw_pill(
            surf,
            layout::reset_btn_rect(),
            "Reset (R)",
            false,
            true,
            self.hover == Some(UiTarget::ResetTimer),
            p,
        );
        self.draw_pill(
            surf,
            layout::dur_plus_rect(),
            "+5m",
            false,
            self.doc.duration_secs < MAX_DURATION_SECS,
            self.hover == Some(UiTarget::DurPlus),
            p,
        );

        // Transport row 2: Complete & Log Now
        self.draw_accent_button(
            surf,
            layout::complete_log_rect(),
            "Complete & Log Now (Enter)",
            Color::rgb(16, 185, 129),
            self.hover == Some(UiTarget::CompleteLog),
            true,
            p,
        );

        // Task note input
        let tr = layout::task_input_rect();
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            20,
            tr.top + (tr.height() - FONT_H) / 2,
            38,
            "Task:",
            c(p.muted),
            POMO_CARD_RECT,
        );
        let focused = self.doc.focus == FocusField::TaskNote;
        surf.fill_rounded_rect(tr, 5, c(p.inset));
        surf.draw_rounded_outline(
            tr,
            5,
            if focused {
                c(p.accent)
            } else if self.hover == Some(UiTarget::TaskInput) {
                c(p.muted)
            } else {
                c(p.line)
            },
        );
        let task_display = if focused {
            format!("{}|", self.doc.task_note)
        } else if self.doc.task_note.is_empty() {
            String::from("Click to enter focus task note...")
        } else {
            self.doc.task_note.clone()
        };
        let task_ink = if self.doc.task_note.is_empty() && !focused {
            c(p.muted)
        } else {
            c(p.text)
        };
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            tr.left + 8,
            tr.top + (tr.height() - FONT_H) / 2,
            tr.width() - 16,
            &task_display,
            task_ink,
            tr,
        );
    }

    fn draw_daily_goal_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(GOAL_CARD_RECT, 8, c(p.surface));
        surf.draw_rounded_outline(GOAL_CARD_RECT, 8, c(p.line));

        let gr = layout::goal_label_rect();
        let ty = gr.top + (gr.height() - FONT_H) / 2;
        self.draw_text_fit(surf, Weight::Bold, 13, gr.left, ty, 126, "Daily Focus Goal", c(p.text), gr);

        let ratio = format!("{}/{} sessions", self.doc.today_focus_sessions(), self.doc.daily_goal);
        self.draw_text_right_fit(
            surf,
            Weight::Bold,
            12,
            gr.left + 128,
            gr.right - 4,
            ty,
            &ratio,
            Color::rgb(52, 211, 153),
            gr,
        );

        self.draw_pill(
            surf,
            layout::goal_minus_rect(),
            "-",
            false,
            self.doc.daily_goal > MIN_DAILY_GOAL,
            self.hover == Some(UiTarget::GoalMinus),
            p,
        );
        self.draw_pill(
            surf,
            layout::goal_plus_rect(),
            "+",
            false,
            self.doc.daily_goal < MAX_DAILY_GOAL,
            self.hover == Some(UiTarget::GoalPlus),
            p,
        );

        // Segmented emerald progress bar
        let bar = layout::goal_bar_rect();
        let goal = self.doc.daily_goal.max(1) as i32;
        let done = self.doc.today_focus_sessions() as i32;
        let gap = 4;
        let seg_w = ((bar.width() - gap * (goal - 1)) / goal).max(8);
        for i in 0..goal {
            let sx = bar.left + i * (seg_w + gap);
            let w = if i == goal - 1 {
                (bar.right - sx).max(seg_w)
            } else {
                seg_w
            };
            let sr = Rect::from_xywh(sx, bar.top, w, bar.height());
            if i < done {
                let col = lerp_color(Color::rgb(16, 165, 112), Color::rgb(52, 232, 158), ((i * 255) / goal.max(1)) as u8);
                surf.fill_rounded_rect(sr, 4, col);
                surf.draw_rounded_outline(sr, 4, Color::rgb(110, 231, 183));
            } else {
                surf.fill_rounded_rect(sr, 4, c(p.inset));
                surf.draw_rounded_outline(sr, 4, c(p.line));
            }
        }

        // Active project & today's focus summary line
        let proj = PROJECTS[self.doc.active_project];
        let dot_y = 516;
        surf.fill_circle(28, dot_y, 5, c(proj.color_rgb), GOAL_CARD_RECT);
        let left_info = format!("Active: {}", proj.name);
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            40,
            508,
            182,
            &left_info,
            c(p.text),
            GOAL_CARD_RECT,
        );
        let right_info = format!(
            "Today {} ({}%)",
            format_hours_mins(self.doc.today_focus_minutes()),
            self.doc.daily_goal_pct()
        );
        self.draw_text_right_fit(
            surf,
            Weight::Regular,
            12,
            224,
            GOAL_CARD_RECT.right - 12,
            508,
            &right_info,
            c(p.muted),
            GOAL_CARD_RECT,
        );
    }

    fn draw_kpi_cards(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let items = [
            (
                "CURRENT STREAK",
                format!("{} days", self.doc.current_streak()),
                Color::rgb(52, 211, 153),
            ),
            (
                "BEST STREAK",
                format!("{} days", self.doc.best_streak()),
                Color::rgb(251, 191, 36),
            ),
            (
                "7-DAY FOCUS",
                format_hours_tenth(self.doc.seven_day_minutes()),
                Color::rgb(56, 189, 248),
            ),
            (
                "TOTAL SESSIONS",
                format!("{}", self.doc.total_sessions()),
                Color::rgb(167, 139, 250),
            ),
        ];

        for (i, (label, val, accent)) in items.iter().enumerate() {
            let r = layout::kpi_card_rect(i);
            surf.fill_rounded_rect(r, 8, c(p.surface));
            surf.draw_rounded_outline(r, 8, c(p.line));
            // Top subtle colored indicator strip
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 8, r.top + 4, r.width() - 16, 3), 1, *accent);
            self.draw_text_fit(
                surf,
                Weight::Bold,
                12,
                r.left + 8,
                r.top + 11,
                r.width() - 16,
                label,
                c(p.muted),
                r,
            );
            self.draw_text_fit(
                surf,
                Weight::Bold,
                16,
                r.left + 8,
                r.top + 32,
                r.width() - 16,
                val,
                *accent,
                r,
            );
        }
    }

    fn draw_heatmap_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(HEATMAP_CARD_RECT, 8, c(p.surface));
        surf.draw_rounded_outline(HEATMAP_CARD_RECT, 8, c(p.line));

        // Header + compact 5-level legend
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            HEATMAP_CARD_RECT.left + 10,
            HEATMAP_CARD_RECT.top + 6,
            174,
            "12-Week Focus Heatmap",
            c(p.text),
            HEATMAP_CARD_RECT,
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            586,
            HEATMAP_CARD_RECT.top + 6,
            30,
            "Less",
            c(p.muted),
            HEATMAP_CARD_RECT,
        );
        for lv in 0..5u8 {
            let lx = 616 + (lv as i32) * 10;
            let lr = Rect::from_xywh(lx, HEATMAP_CARD_RECT.top + 10, 8, 8);
            surf.fill_rounded_rect(lr, 2, heatmap_color(lv, c(p.inset)));
        }
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            668,
            HEATMAP_CARD_RECT.top + 6,
            22,
            "+",
            c(p.muted),
            HEATMAP_CARD_RECT,
        );

        // Day-of-week labels (Mon, Wed, Fri)
        for (row, lbl) in [(1usize, "Mon"), (3usize, "Wed"), (5usize, "Fri")] {
            let cell = layout::heatmap_cell_rect(0, row);
            self.draw_text_fit(
                surf,
                Weight::Regular,
                12,
                HEATMAP_CARD_RECT.left + 8,
                cell.top - 3,
                30,
                lbl,
                c(p.muted),
                HEATMAP_CARD_RECT,
            );
        }

        // 12x7 Emerald intensity grid
        let inset = c(p.inset);
        for col in 0..HEATMAP_WEEKS {
            for row in 0..7 {
                let day = col * 7 + row;
                let cell = layout::heatmap_cell_rect(col, row);
                let lv = self.doc.day_level(day);
                surf.fill_rounded_rect(cell, 2, heatmap_color(lv, inset));

                let is_sel = self.doc.selected_day == day;
                let is_hov = self.hover == Some(UiTarget::HeatmapDay(day));
                if is_sel {
                    surf.draw_rounded_outline(cell, 2, Color::rgb(255, 255, 255));
                } else if is_hov {
                    surf.draw_rounded_outline(cell, 2, c(p.accent));
                } else if day == TODAY_IDX {
                    surf.draw_rounded_outline(cell, 2, Color::rgb(110, 231, 183));
                }
            }
        }

        // Bottom caption for selected day
        let ir = layout::heatmap_info_rect();
        let sd = self.doc.selected_day;
        let smins = self.doc.day_minutes(sd);
        let info = format!(
            "{} ({}) · {}m · {} sess · Lv{}",
            date_for_day(sd).iso_string(),
            weekday_name(sd),
            smins,
            self.doc.day_sessions(sd),
            heatmap_level(smins)
        );
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            ir.left,
            ir.top,
            ir.width(),
            &info,
            c(p.muted),
            ir,
        );
    }

    fn draw_weekbar_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(WEEKBAR_CARD_RECT, 8, c(p.surface));
        surf.draw_rounded_outline(WEEKBAR_CARD_RECT, 8, c(p.line));

        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            WEEKBAR_CARD_RECT.left + 10,
            WEEKBAR_CARD_RECT.top + 6,
            95,
            "Last 7 Days",
            c(p.text),
            WEEKBAR_CARD_RECT,
        );
        self.draw_text_right_fit(
            surf,
            Weight::Bold,
            12,
            WEEKBAR_CARD_RECT.left + 100,
            WEEKBAR_CARD_RECT.right - 10,
            WEEKBAR_CARD_RECT.top + 6,
            &format_hours_mins(self.doc.seven_day_minutes()),
            Color::rgb(56, 189, 248),
            WEEKBAR_CARD_RECT,
        );

        let max_mins = ((HEATMAP_DAYS - 7)..HEATMAP_DAYS)
            .map(|d| self.doc.day_minutes(d))
            .max()
            .unwrap_or(60)
            .max(60);

        for i in 0..7 {
            let day = HEATMAP_DAYS - 7 + i;
            let br = layout::weekbar_rect(i);
            let mins = self.doc.day_minutes(day);
            let is_sel = self.doc.selected_day == day;
            let is_hov = self.hover == Some(UiTarget::WeekBar(i));

            // Track background
            let track = Rect::new(br.left, br.top + 14, br.right, br.bottom);
            surf.fill_rounded_rect(track, 3, c(p.inset));

            let max_h = track.height() - 2;
            let fill_h = if mins == 0 {
                0
            } else {
                ((mins as i64 * max_h as i64) / max_mins as i64).clamp(4, max_h as i64) as i32
            };
            if fill_h > 0 {
                let fill = Rect::new(track.left + 1, track.bottom - fill_h - 1, track.right - 1, track.bottom - 1);
                let col = if day == TODAY_IDX {
                    Color::rgb(52, 211, 153)
                } else if is_sel {
                    Color::rgb(56, 189, 248)
                } else {
                    Color::rgb(16, 155, 102)
                };
                surf.fill_rounded_rect(fill, 2, col);
            }
            if is_sel {
                surf.draw_rounded_outline(track, 3, Color::rgb(255, 255, 255));
            } else if is_hov {
                surf.draw_rounded_outline(track, 3, c(p.accent));
            }

            // Tiny minute value above selected/today bar
            if is_sel || day == TODAY_IDX {
                let m_lbl = format!("{}", mins);
                let m_rect = Rect::from_xywh(br.left - 4, br.top - 2, br.width() + 8, 16);
                self.draw_text_centered_fit(surf, Weight::Regular, 12, m_rect, &m_lbl, c(p.text));
            }

            // Day abbreviation below bar
            let lbl_rect = Rect::from_xywh(br.left - 3, br.bottom + 3, br.width() + 6, 18);
            self.draw_text_centered_fit(
                surf,
                if day == TODAY_IDX || is_sel { Weight::Bold } else { Weight::Regular },
                12,
                lbl_rect,
                weekday_short(day),
                if day == TODAY_IDX { Color::rgb(52, 211, 153) } else { c(p.muted) },
            );
        }
    }

    fn draw_projects_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(PROJECTS_CARD_RECT, 8, c(p.surface));
        surf.draw_rounded_outline(PROJECTS_CARD_RECT, 8, c(p.line));

        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            PROJECTS_CARD_RECT.left + 10,
            PROJECTS_CARD_RECT.top + 6,
            240,
            "Projects & Time Distribution",
            c(p.text),
            PROJECTS_CARD_RECT,
        );
        let total_str = format!("Total: {}", format_hours_mins(self.doc.total_focus_minutes()));
        self.draw_text_right_fit(
            surf,
            Weight::Bold,
            12,
            PROJECTS_CARD_RECT.left + 260,
            PROJECTS_CARD_RECT.right - 12,
            PROJECTS_CARD_RECT.top + 6,
            &total_str,
            c(p.muted),
            PROJECTS_CARD_RECT,
        );

        let max_proj = (0..PROJECT_COUNT)
            .map(|i| self.doc.project_minutes(i))
            .max()
            .unwrap_or(1)
            .max(1);

        for (i, proj) in PROJECTS.iter().enumerate() {
            let rr = layout::project_row_rect(i);
            let active = self.doc.active_project == i;
            let hovered = self.hover == Some(UiTarget::ProjectRow(i));
            let pcol = c(proj.color_rgb);

            if active {
                let bg = lerp_color(c(p.raised), pcol, 42);
                surf.fill_rounded_rect(rr, 4, bg);
                surf.draw_rounded_outline(rr, 4, pcol);
            } else if hovered {
                surf.fill_rounded_rect(rr, 4, c(p.raised));
            }

            // Project color dot
            surf.fill_circle(rr.left + 9, rr.top + rr.height() / 2, 4, pcol, rr);

            let ty = rr.top + (rr.height() - FONT_H) / 2;
            self.draw_text_fit(
                surf,
                if active { Weight::Bold } else { Weight::Regular },
                12,
                rr.left + 19,
                ty,
                130,
                proj.name,
                c(p.text),
                rr,
            );

            // Horizontal distribution bar track & fill
            let bar_x = rr.left + 154;
            let bar_w = 200;
            let bar_r = Rect::from_xywh(bar_x, rr.top + 5, bar_w, 8);
            surf.fill_rounded_rect(bar_r, 4, c(p.inset));

            let mins = self.doc.project_minutes(i);
            let fill_w = ((mins as i64 * bar_w as i64) / max_proj as i64).clamp(0, bar_w as i64) as i32;
            if fill_w > 0 {
                surf.fill_rounded_rect(Rect::from_xywh(bar_x, rr.top + 5, fill_w.max(4), 8), 4, pcol);
            }

            let pct_s = format!("{}%", self.doc.project_share_pct(i));
            self.draw_text_right_fit(surf, Weight::Regular, 12, bar_x + bar_w + 4, bar_x + bar_w + 40, ty, &pct_s, c(p.muted), rr);

            let dur_s = format_hours_mins(mins);
            self.draw_text_right_fit(
                surf,
                Weight::Bold,
                12,
                bar_x + bar_w + 42,
                rr.right - 6,
                ty,
                &dur_s,
                if active { pcol } else { c(p.text) },
                rr,
            );
        }
    }

    fn draw_sessions_card(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(SESSIONS_CARD_RECT, 8, c(p.surface));
        surf.draw_rounded_outline(SESSIONS_CARD_RECT, 8, c(p.line));

        let hdr = format!("Recent Sessions ({})", self.doc.sessions.len());
        self.draw_text_fit(
            surf,
            Weight::Bold,
            12,
            SESSIONS_CARD_RECT.left + 10,
            SESSIONS_CARD_RECT.top + 8,
            240,
            &hdr,
            c(p.text),
            SESSIONS_CARD_RECT,
        );

        let can_prev = self.doc.session_scroll > 0;
        let can_next = self.doc.session_scroll + VISIBLE_SESSION_ROWS < self.doc.sessions.len();
        self.draw_pill(surf, layout::sess_prev_rect(), "Prev", false, can_prev, self.hover == Some(UiTarget::SessPrev), p);
        self.draw_pill(surf, layout::sess_next_rect(), "Next", false, can_next, self.hover == Some(UiTarget::SessNext), p);

        let del_r = layout::del_last_rect();
        let del_enabled = !self.doc.sessions.is_empty();
        let del_hov = self.hover == Some(UiTarget::DelLast) && del_enabled;
        let del_bg = if del_hov {
            lerp_color(c(p.raised), c(p.danger), 70)
        } else {
            c(p.inset)
        };
        surf.fill_rounded_rect(del_r, 4, del_bg);
        surf.draw_rounded_outline(del_r, 4, if del_enabled { c(p.danger) } else { c(p.line) });
        self.draw_text_centered_fit(
            surf,
            Weight::Bold,
            12,
            del_r,
            "Del Last",
            if del_enabled { c(p.danger) } else { c(p.muted) },
        );

        let vis = self.doc.visible_session_entries();
        if vis.is_empty() {
            let empty_r = Rect::from_xywh(398, 486, 464, 24);
            self.draw_text_centered_fit(
                surf,
                Weight::Regular,
                12,
                empty_r,
                "No logged sessions yet — press Enter or +25m to log focus time.",
                c(p.muted),
            );
            return;
        }

        for (r, entry) in vis.iter().enumerate() {
            let rr = layout::session_row_rect(r);
            let selected = self.doc.selected_session_id == Some(entry.id);
            let hovered = self.hover == Some(UiTarget::SessionRow(r));
            let proj = PROJECTS[entry.project_idx.min(PROJECT_COUNT - 1)];

            if selected {
                surf.fill_rounded_rect(rr, 4, c(p.selection));
                surf.draw_rounded_outline(rr, 4, c(p.accent));
            } else if hovered {
                surf.fill_rounded_rect(rr, 4, c(p.raised));
            } else if r % 2 == 1 {
                surf.fill_rounded_rect(rr, 4, lerp_color(c(p.surface), c(p.inset), 95));
            }

            let fg = if selected { c(p.on_selection) } else { c(p.text) };
            let muted = if selected { c(p.on_selection) } else { c(p.muted) };
            let ty = rr.top + (rr.height() - FONT_H) / 2;

            // Date + HH:MM
            let dt = format!("{} {}", date_for_day(entry.day_idx).short_md(), entry.time_hm);
            self.draw_text_fit(surf, Weight::Regular, 12, rr.left + 4, ty, 72, &dt, muted, rr);

            // Project dot + short name
            surf.fill_circle(rr.left + 84, rr.top + rr.height() / 2, 3, c(proj.color_rgb), rr);
            self.draw_text_fit(surf, Weight::Bold, 12, rr.left + 92, ty, 82, proj.short_name, fg, rr);

            // Task note
            self.draw_text_fit(surf, Weight::Regular, 12, rr.left + 178, ty, 190, &entry.task, fg, rr);

            // Duration
            let mins_s = format!("{}m", entry.duration_min);
            self.draw_text_right_fit(surf, Weight::Bold, 12, rr.left + 372, rr.left + 408, ty, &mins_s, fg, rr);

            // Mode badge
            let tag_r = Rect::from_xywh(rr.left + 414, rr.top + 2, 46, 14);
            let mcol = c(entry.mode.accent_rgb());
            surf.fill_rounded_rect(tag_r, 3, lerp_color(c(p.inset), mcol, 64));
            self.draw_text_centered_fit(surf, Weight::Bold, 12, tag_r, entry.mode.short_tag(), Color::rgb(255, 255, 255));
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let state = if self.doc.running { "RUNNING" } else { "PAUSED" };
        let line = format!(
            "{}  |  {} {}/{}  |  {}  |  Goal {}/{}  |  {}",
            state,
            self.doc.mode.label(),
            format_mmss(self.doc.remaining_secs),
            format_mmss(self.doc.duration_secs),
            PROJECTS[self.doc.active_project].name,
            self.doc.today_focus_sessions(),
            self.doc.daily_goal,
            self.doc.status
        );
        let sr = layout::status_label_rect();
        self.draw_text_fit(
            surf,
            Weight::Regular,
            12,
            sr.left,
            STATUS_RECT.top + 4,
            sr.width(),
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
        "FocusTimer",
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
                        let ts = now_ms();
                        app.doc.sem_log.log_human(
                            ts,
                            semantic::NID_APP_CTL,
                            "key",
                            "FocusTimer",
                            &format!("vk=0x{:02x}", k.vk),
                        );
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let was_running = app.doc.running;
                    let ts_ms = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("focustimer"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        ts_ms,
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
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        if app.doc.running && !was_running {
                            app.arm_tick_timer();
                        }
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let vis = app.doc.visible_session_entries().len();
                            if let Some(target) = layout::hit_ui(p.x, p.y, vis) {
                                app.handle_click(target);
                                redraw = true;
                                publish_sem = true;
                            } else if app.doc.focus != FocusField::None {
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
                        } else {
                            let vis = app.doc.visible_session_entries().len();
                            let nh = layout::hit_ui(p.x, p.y, vis);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if SESSIONS_CARD_RECT.contains_point(p.x, p.y) {
                            let ts = now_ms();
                            if p.wheel < 0 {
                                app.doc.scroll_sessions(1);
                                app.doc.sem_log.log_human(
                                    ts,
                                    semantic::NID_SESS_SCROLL,
                                    "wheel",
                                    "Recent Sessions",
                                    "down",
                                );
                                redraw = true;
                                publish_sem = true;
                            } else if p.wheel > 0 {
                                app.doc.scroll_sessions(-1);
                                app.doc.sem_log.log_human(
                                    ts,
                                    semantic::NID_SESS_SCROLL,
                                    "wheel",
                                    "Recent Sessions",
                                    "up",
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

        // Smooth 1-second timer tick ONLY while `running == true`
        if app.doc.running {
            let now = syscall::clock_ns();
            if now >= app.next_tick_ns {
                let ticks = ((now - app.next_tick_ns) / ONE_SEC_NS).min(5) + 1;
                for _ in 0..ticks {
                    if app.doc.tick_second() {
                        redraw = true;
                        publish_sem = true;
                    }
                    if !app.doc.running {
                        break;
                    }
                }
                app.next_tick_ns = now.saturating_add(ONE_SEC_NS);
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
        if client.is_disconnected() {
            return 0;
        }

        // Zero-CPU idle when paused (`wait_forever`), timed 1s wait ONLY while running!
        let wait_res = if app.doc.running {
            let now = syscall::clock_ns();
            let remain = app.next_tick_ns.saturating_sub(now).max(10_000_000);
            client.wait_next(&[], remain).map(|_| ())
        } else {
            client.wait_forever()
        };
        if wait_res.is_err() {
            return 0;
        }
    }
}
