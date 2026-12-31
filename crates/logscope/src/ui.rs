//! LogScope — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, terminal-observability dark-glass aesthetic, stacked
//! 16-bucket severity timeline histogram, anomaly summary KPI strip, and strict
//! `uitk::fonts::text_width` zero-overflow measurement.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, FieldIme, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_NEXT, VK_PRIOR,
    VK_RETURN, VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::engine::{now_ms, LogDocument};
use crate::layout::{
    self, UiTarget, COL_LAT_W, COL_LAT_X, COL_LVL_W, COL_LVL_X, COL_MARK_W, COL_MARK_X, COL_MSG_W,
    COL_MSG_X, COL_SVC_W, COL_SVC_X, COL_TIME_W, COL_TIME_X, FILTER_BAR_RECT, HIST_BUCKETS,
    INSPECTOR_RECT, LOG_PANE_RECT, SERVICE_SLOT_COUNT, STATUS_RECT, TIMELINE_PANEL_RECT,
    TOOLBAR_RECT, VISIBLE_LOG_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{format_axis_time, FocusField, InspectorTab, LogFormat, Severity};
use crate::semantic::{
    self, NID_APP_CTL, NID_BOOKMARKS_ONLY, NID_BUCKET_BASE, NID_CLEAR_BUCKET, NID_CLEAR_SEARCH,
    NID_EXPORT_CSV, NID_EXPORT_JSONL, NID_EXPORT_MD, NID_LOAD_LOG, NID_LOG_ROW_BASE,
    NID_LOG_SCROLL, NID_NEXT_BOOKMARK, NID_NEXT_ERROR, NID_PATH_INPUT, NID_PREV_ERROR,
    NID_RELOAD_DEMO, NID_RESET_FILTERS, NID_SAVE_SESSION, NID_SCROLL_DOWN, NID_SCROLL_UP,
    NID_SEARCH_INPUT, NID_SEV_ALL, NID_SEV_BASE, NID_SVC_ALL, NID_SVC_BASE, NID_TAB_FIELDS,
    NID_TAB_RAW, NID_TOGGLE_BOOKMARK,
};

// High-contrast observability severity & badge colors
const COL_FATAL: Color = Color::rgb(232, 121, 249);
const COL_FATAL_BG: Color = Color::rgb(70, 22, 84);
const COL_ERROR: Color = Color::rgb(251, 113, 133);
const COL_ERROR_BG: Color = Color::rgb(76, 24, 38);
const COL_WARN: Color = Color::rgb(251, 191, 36);
const COL_WARN_BG: Color = Color::rgb(64, 48, 16);
const COL_INFO: Color = Color::rgb(52, 211, 153);
const COL_INFO_BG: Color = Color::rgb(14, 52, 42);
const COL_DEBUG: Color = Color::rgb(96, 165, 250);
const COL_DEBUG_BG: Color = Color::rgb(20, 42, 72);

const COL_GOLD: Color = Color::rgb(250, 204, 21);
const COL_CYAN: Color = Color::rgb(56, 189, 248);
const COL_VIOLET: Color = Color::rgb(167, 139, 250);
const COL_TEAL: Color = Color::rgb(45, 212, 191);
const COL_INK_DARK: Color = Color::rgb(11, 16, 26);

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn blend(a: Color, b: Color, num: i32, den: i32) -> Color {
    if den <= 0 {
        return a;
    }
    let t = num.clamp(0, den);
    let mix = |x: u8, y: u8| -> u8 {
        ((x as i32) + (((y as i32) - (x as i32)) * t) / den).clamp(0, 255) as u8
    };
    Color::rgb(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
}

#[inline]
fn severity_color(sev: Severity) -> Color {
    match sev {
        Severity::Fatal => COL_FATAL,
        Severity::Error => COL_ERROR,
        Severity::Warn => COL_WARN,
        Severity::Info => COL_INFO,
        Severity::Debug => COL_DEBUG,
    }
}

#[inline]
fn severity_tint(sev: Severity) -> Color {
    match sev {
        Severity::Fatal => COL_FATAL_BG,
        Severity::Error => COL_ERROR_BG,
        Severity::Warn => COL_WARN_BG,
        Severity::Info => COL_INFO_BG,
        Severity::Debug => COL_DEBUG_BG,
    }
}

#[inline]
fn format_color(fmt: LogFormat) -> Color {
    match fmt {
        LogFormat::Jsonl => COL_CYAN,
        LogFormat::Syslog => COL_VIOLET,
        LogFormat::KernelCom2 => COL_TEAL,
        LogFormat::Plain => Color::rgb(148, 163, 184),
    }
}

/// Measure UTF-8 text with `uitk::fonts::text_width` and truncate cleanly with `...`
/// on valid character boundaries so text NEVER overflows or clips its container.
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

/// Keep the trailing portion of a text input so newly typed characters stay visible.
fn fit_text_tail(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 6 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let prefix = "..";
    let pref_w = fonts::text_width(weight, px, prefix);
    let budget = (max_w - pref_w).max(0);
    let chars: Vec<char> = text.chars().collect();
    let mut start = chars.len();
    let mut buf = String::new();
    while start > 0 {
        let mut cand = String::new();
        for &ch in &chars[start - 1..] {
            cand.push(ch);
        }
        if fonts::text_width(weight, px, &cand) > budget {
            break;
        }
        buf = cand;
        start -= 1;
    }
    let mut out = String::from(prefix);
    out.push_str(&buf);
    out
}

/// Wrap text into at most `max_lines` visual lines, each strictly <= `max_w` px.
fn wrap_text_lines(weight: Weight, px: u16, text: &str, max_w: i32, max_lines: usize) -> Vec<String> {
    if max_w <= 8 || max_lines == 0 || text.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();

    for ch in text.chars() {
        if ch == '\n' || ch == '\r' {
            lines.push(cur);
            cur = String::new();
            if lines.len() >= max_lines {
                return lines;
            }
            continue;
        }
        cur.push(ch);
        if fonts::text_width(weight, px, &cur) > max_w {
            cur.pop();
            // Try breaking at last space if reasonable
            if let Some(sp) = cur.rfind(' ') {
                if sp >= cur.len() / 2 {
                    let rem = String::from(&cur[sp + 1..]);
                    cur.truncate(sp);
                    lines.push(cur);
                    if lines.len() >= max_lines {
                        if let Some(last) = lines.last_mut() {
                            *last = fit_text_ellipsis(weight, px, last, max_w);
                        }
                        return lines;
                    }
                    cur = rem;
                    cur.push(ch);
                    continue;
                }
            }
            if lines.len() + 1 >= max_lines {
                let fitted = fit_text_ellipsis(weight, px, &cur, max_w);
                lines.push(fitted);
                return lines;
            }
            lines.push(cur);
            cur = String::new();
            cur.push(ch);
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(fit_text_ellipsis(weight, px, &cur, max_w));
    }
    lines
}

pub struct App {
    doc: LogDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    ime: FieldIme,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: LogDocument::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            ime: FieldIme::default(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn flush_ime(&mut self) {
        match self.doc.focus {
            FocusField::Search => {
                let before = self.doc.search_query.len();
                self.ime.flush(&mut self.doc.search_query);
                if self.doc.search_query.len() != before {
                    self.doc.list_scroll = 0;
                    self.doc.recompute();
                    self.doc.ensure_selected_visible();
                }
            }
            FocusField::FilePath => {
                self.ime.flush(&mut self.doc.file_path);
            }
            FocusField::None => {
                let mut sink = String::new();
                self.ime.flush(&mut sink);
            }
        }
    }

    fn set_focus(&mut self, next: FocusField) {
        if self.doc.focus != next {
            self.flush_ime();
            self.doc.focus = next;
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.doc);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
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
            "logscope",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::SearchInput => {
                self.set_focus(FocusField::Search);
                self.doc.status = String::from("Filter: substring, *wildcard*, or !negate");
                self.doc.sem_log.log_human(ts, NID_SEARCH_INPUT, "focus", "Search Filter", "edit");
                return;
            }
            UiTarget::PathInput => {
                self.set_focus(FocusField::FilePath);
                self.doc.status = String::from("Edit log/session path — Enter to load");
                self.doc.sem_log.log_human(ts, NID_PATH_INPUT, "focus", "File Path", "edit");
                return;
            }
            _ => {
                self.set_focus(FocusField::None);
            }
        }

        match target {
            UiTarget::LoadLog => {
                if let Err(e) = self.doc.load_file_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_LOAD_LOG, "click", "Load Log", &self.doc.status);
            }
            UiTarget::SaveSession => {
                if let Err(e) = self.doc.save_session_to_fs(&mut self.fs) {
                    self.doc.status = format!("Session save failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_SAVE_SESSION, "click", "Save Session", &self.doc.status);
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_demo();
                self.doc.sem_log.log_human(ts, NID_RELOAD_DEMO, "click", "Reload Demo", "48 events");
            }
            UiTarget::ExportCsv => {
                if let Err(e) = self.doc.export_csv_to_fs(&mut self.fs) {
                    self.doc.status = format!("CSV export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_CSV, "click", "Export CSV", &self.doc.status);
            }
            UiTarget::ExportMd => {
                if let Err(e) = self.doc.export_markdown_to_fs(&mut self.fs) {
                    self.doc.status = format!("Report export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_MD, "click", "Export MD", &self.doc.status);
            }
            UiTarget::ExportJsonl => {
                if let Err(e) = self.doc.export_jsonl_to_fs(&mut self.fs) {
                    self.doc.status = format!("JSONL export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_JSONL, "click", "Export JSONL", &self.doc.status);
            }
            UiTarget::NextError => {
                self.doc.jump_next_error();
                self.doc.sem_log.log_human(ts, NID_NEXT_ERROR, "jump", "Next Error", &self.doc.status);
            }
            UiTarget::ToggleBookmark => {
                self.doc.toggle_bookmark_selected();
                self.doc.sem_log.log_human(ts, NID_TOGGLE_BOOKMARK, "toggle", "Bookmark", &self.doc.status);
            }
            UiTarget::BookmarksOnly => {
                self.doc.toggle_bookmarks_only();
                self.doc.sem_log.log_human(ts, NID_BOOKMARKS_ONLY, "toggle", "Bookmarks Only", &self.doc.status);
            }
            UiTarget::ResetFilters => {
                self.doc.reset_all_filters();
                self.doc.sem_log.log_human(ts, NID_RESET_FILTERS, "click", "Reset Filters", "all");
            }
            UiTarget::ClearSearch => {
                self.doc.clear_search();
                self.doc.sem_log.log_human(ts, NID_CLEAR_SEARCH, "click", "Clear Search", "cleared");
            }
            UiTarget::SevAll => {
                self.doc.set_all_severities();
                self.doc.sem_log.log_human(ts, NID_SEV_ALL, "filter", "Severity ALL", &self.doc.status);
            }
            UiTarget::SevLevel(i) => {
                if let Some(&sev) = Severity::ALL.get(i) {
                    self.doc.toggle_severity(sev);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_SEV_BASE + i as u32,
                        "toggle",
                        sev.label(),
                        if self.doc.severity_enabled(sev) { "on" } else { "off" },
                    );
                }
            }
            UiTarget::SvcAll => {
                self.doc.select_service_all();
                self.doc.sem_log.log_human(ts, NID_SVC_ALL, "filter", "Service All", &self.doc.status);
            }
            UiTarget::SvcSlot(i) => {
                self.doc.select_service_slot(i);
                self.doc.sem_log.log_human(
                    ts,
                    NID_SVC_BASE + i as u32,
                    "filter",
                    "Service",
                    self.doc.service_filter.as_deref().unwrap_or("all"),
                );
            }
            UiTarget::ClearBucket => {
                self.doc.clear_bucket();
                self.doc.sem_log.log_human(ts, NID_CLEAR_BUCKET, "filter", "Time Bucket", "all");
            }
            UiTarget::Bucket(b) => {
                self.doc.toggle_bucket(b);
                self.doc.sem_log.log_human(
                    ts,
                    NID_BUCKET_BASE + b as u32,
                    "bucket",
                    &format!("Bin {}", b + 1),
                    &self.doc.status,
                );
            }
            UiTarget::LogRow(r) => {
                self.doc.select_visible_row(r);
                self.doc.sem_log.log_human(
                    ts,
                    NID_LOG_ROW_BASE + r as u32,
                    "select",
                    "Log Row",
                    &self.doc.status,
                );
            }
            UiTarget::ScrollUp => {
                self.doc.scroll_list(-4);
                self.doc.sem_log.log_human(
                    ts,
                    NID_SCROLL_UP,
                    "scroll",
                    "Log Stream",
                    &format!("offset={}", self.doc.list_scroll),
                );
            }
            UiTarget::ScrollDown => {
                self.doc.scroll_list(4);
                self.doc.sem_log.log_human(
                    ts,
                    NID_SCROLL_DOWN,
                    "scroll",
                    "Log Stream",
                    &format!("offset={}", self.doc.list_scroll),
                );
            }
            UiTarget::TabFields => {
                self.doc.inspector_tab = InspectorTab::Fields;
                self.doc.status = String::from("Inspector: Structured Fields");
                self.doc.sem_log.log_human(ts, NID_TAB_FIELDS, "tab", "Inspector", "fields");
            }
            UiTarget::TabRaw => {
                self.doc.inspector_tab = InspectorTab::Raw;
                self.doc.status = String::from("Inspector: Raw Line & Surrounding Context");
                self.doc.sem_log.log_human(ts, NID_TAB_RAW, "tab", "Inspector", "raw");
            }
            UiTarget::PrevError => {
                self.doc.jump_prev_error();
                self.doc.sem_log.log_human(ts, NID_PREV_ERROR, "jump", "Prev Error", &self.doc.status);
            }
            UiTarget::NextBookmark => {
                self.doc.jump_next_bookmark();
                self.doc.sem_log.log_human(ts, NID_NEXT_BOOKMARK, "jump", "Next Bookmark", &self.doc.status);
            }
            UiTarget::SearchInput | UiTarget::PathInput => {}
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        // Global Ctrl shortcuts
        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'f' => {
                        self.set_focus(FocusField::Search);
                        self.doc.status = String::from("Filter: substring, *wildcard*, or !negate");
                        return true;
                    }
                    b's' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.save_session_to_fs(&mut self.fs) {
                            self.doc.status = format!("Session save failed: {e}");
                        }
                        return true;
                    }
                    b'o' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.load_file_from_fs(&self.fs) {
                            self.doc.status = format!("Load failed: {e}");
                        }
                        return true;
                    }
                    b'e' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.export_csv_to_fs(&mut self.fs) {
                            self.doc.status = format!("CSV export failed: {e}");
                        }
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        // Focused textboxes (Search / FilePath)
        if self.doc.focus == FocusField::Search {
            self.ime.sync(&mut self.doc.search_query, input);
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    self.set_focus(FocusField::None);
                    return true;
                }
                VK_BACK => {
                    self.ime.backspace(&mut self.doc.search_query);
                    self.doc.list_scroll = 0;
                    self.doc.recompute();
                    self.doc.ensure_selected_visible();
                    return true;
                }
                _ => {
                    if let Some(true) = self.ime.key(&mut self.doc.search_query, vk, mods, 96) {
                        self.doc.list_scroll = 0;
                        self.doc.recompute();
                        self.doc.ensure_selected_visible();
                        return true;
                    }
                    return false;
                }
            }
        }

        if self.doc.focus == FocusField::FilePath {
            self.ime.sync(&mut self.doc.file_path, input);
            match vk {
                VK_ESCAPE => {
                    self.set_focus(FocusField::None);
                    return true;
                }
                VK_RETURN => {
                    self.flush_ime();
                    if let Err(e) = self.doc.load_file_from_fs(&self.fs) {
                        self.doc.status = format!("Load failed: {e}");
                    }
                    self.doc.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    self.ime.backspace(&mut self.doc.file_path);
                    return true;
                }
                _ => {
                    if let Some(true) = self.ime.key(&mut self.doc.file_path, vk, mods, 96) {
                        return true;
                    }
                    return false;
                }
            }
        }

        // Navigation & quick triage shortcuts when unfocused
        match vk {
            VK_UP => return self.doc.move_selection(-1),
            VK_DOWN => return self.doc.move_selection(1),
            VK_PRIOR => return self.doc.move_selection(-8),
            VK_NEXT => return self.doc.move_selection(8),
            VK_HOME => {
                if !self.doc.filtered_indices.is_empty() {
                    let id = self.doc.entries[self.doc.filtered_indices[0]].id;
                    self.doc.selected_entry_id = Some(id);
                    self.doc.ensure_selected_visible();
                    return true;
                }
                return false;
            }
            VK_END => {
                if let Some(&last_idx) = self.doc.filtered_indices.last() {
                    self.doc.selected_entry_id = Some(self.doc.entries[last_idx].id);
                    self.doc.ensure_selected_visible();
                    return true;
                }
                return false;
            }
            VK_TAB => {
                self.doc.inspector_tab = match self.doc.inspector_tab {
                    InspectorTab::Fields => InspectorTab::Raw,
                    InspectorTab::Raw => InspectorTab::Fields,
                };
                return true;
            }
            VK_ESCAPE => {
                if self.doc.selected_bucket.is_some() {
                    self.doc.clear_bucket();
                    return true;
                }
                if !self.doc.search_query.is_empty() {
                    self.doc.clear_search();
                    return true;
                }
                return false;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, mods) {
            match b {
                b'/' => {
                    self.set_focus(FocusField::Search);
                    self.doc.status = String::from("Filter: substring, *wildcard*, or !negate");
                    return true;
                }
                b'b' | b'B' => {
                    self.doc.toggle_bookmark_selected();
                    return true;
                }
                b'e' => {
                    self.doc.jump_next_error();
                    return true;
                }
                b'E' => {
                    if shift {
                        self.doc.jump_prev_error();
                    } else {
                        self.doc.jump_next_error();
                    }
                    return true;
                }
                b'm' | b'M' => {
                    self.doc.toggle_bookmarks_only();
                    return true;
                }
                b'j' => return self.doc.move_selection(1),
                b'k' => return self.doc.move_selection(-1),
                b'0' => {
                    self.doc.set_all_severities();
                    return true;
                }
                b'1' => {
                    self.doc.toggle_severity(Severity::Fatal);
                    return true;
                }
                b'2' => {
                    self.doc.toggle_severity(Severity::Error);
                    return true;
                }
                b'3' => {
                    self.doc.toggle_severity(Severity::Warn);
                    return true;
                }
                b'4' => {
                    self.doc.toggle_severity(Severity::Info);
                    return true;
                }
                b'5' => {
                    self.doc.toggle_severity(Severity::Debug);
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, self.doc.visible_rows_count()) {
            Some(UiTarget::SearchInput | UiTarget::PathInput) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering Helpers (strict `text_width` measurement, zero overflow)
    // ========================================================================

    fn draw_pill_btn(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        bg: Color,
        border: Color,
        fg: Color,
        weight: Weight,
        px: u16,
    ) {
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let clip = Rect::new(rect.left + 3, rect.top + 1, rect.right - 3, rect.bottom - 1);
        let safe = fit_text_ellipsis(weight, px, label, (rect.width() - 8).max(4));
        let tw = fonts::text_width(weight, px, &safe);
        let tx = rect.left + ((rect.width() - tw) / 2).max(4);
        let ty = rect.top + ((rect.height() - px as i32) / 2).max(1) - 1;
        fonts::draw_text(surf, &self.font, weight, px, tx, ty, &safe, fg, clip);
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
        let bg = c(p.inset);
        let border = if focused { COL_CYAN } else { c(p.line) };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);

        let inner = Rect::new(rect.left + 7, rect.top + 2, rect.right - 7, rect.bottom - 2);
        let max_w = (inner.width() - 2).max(8);
        let px = 12u16;
        let ty = rect.top + ((rect.height() - px as i32) / 2).max(2) - 1;

        if value.is_empty() && !focused {
            let safe = fit_text_ellipsis(Weight::Regular, px, placeholder, max_w);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                px,
                inner.left,
                ty,
                &safe,
                c(p.muted),
                inner,
            );
        } else {
            let shown = if focused {
                let mut s = self.ime.shown(value);
                s.push('|');
                fit_text_tail(Weight::Regular, px, &s, max_w)
            } else {
                fit_text_ellipsis(Weight::Regular, px, value, max_w)
            };
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                px,
                inner.left,
                ty,
                &shown,
                c(p.text),
                inner,
            );
        }
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_textbox(
            surf,
            layout::path_input_rect(),
            &self.doc.file_path,
            "/home/app.log",
            self.doc.focus == FocusField::FilePath,
            p,
        );

        let btn_specs: [(UiTarget, Rect, &str, bool, Option<Color>); 10] = [
            (UiTarget::LoadLog, layout::load_log_rect(), "Load", false, None),
            (UiTarget::SaveSession, layout::save_session_rect(), "Session", false, None),
            (UiTarget::ReloadDemo, layout::reload_demo_rect(), "Demo", false, None),
            (UiTarget::ExportCsv, layout::export_csv_rect(), "CSV", false, Some(COL_TEAL)),
            (UiTarget::ExportMd, layout::export_md_rect(), "Report MD", false, Some(COL_CYAN)),
            (UiTarget::ExportJsonl, layout::export_jsonl_rect(), "JSONL", false, Some(COL_VIOLET)),
            (UiTarget::NextError, layout::next_error_rect(), "Next Err (E)", false, Some(COL_ERROR)),
            (
                UiTarget::ToggleBookmark,
                layout::toggle_bookmark_rect(),
                "Mark (B)",
                self.doc.selected_entry().map(|e| e.bookmarked).unwrap_or(false),
                Some(COL_GOLD),
            ),
            (
                UiTarget::BookmarksOnly,
                layout::bookmarks_only_rect(),
                "",
                self.doc.bookmarks_only,
                Some(COL_GOLD),
            ),
            (UiTarget::ResetFilters, layout::reset_filters_rect(), "Reset", false, None),
        ];

        // Vertical separators
        surf.fill_rect(Rect::from_xywh(377, 40, 1, 20), c(p.line));
        surf.fill_rect(Rect::from_xywh(575, 40, 1, 20), c(p.line));

        let bm_only_label = format!("* {}", self.doc.bookmark_count);
        for (target, rect, raw_lbl, active, tint) in btn_specs {
            let lbl = if target == UiTarget::BookmarksOnly {
                bm_only_label.as_str()
            } else {
                raw_lbl
            };
            let hovered = self.hover == Some(target);
            let (bg, border, fg) = if active {
                let acc = tint.unwrap_or(c(p.accent));
                (blend(c(p.inset), acc, 38, 100), acc, acc)
            } else if hovered {
                let acc = tint.unwrap_or(c(p.accent));
                (blend(c(p.raised), acc, 22, 100), acc, c(p.text))
            } else {
                let fg_col = tint.map(|t| blend(c(p.text), t, 45, 100)).unwrap_or_else(|| c(p.text));
                (c(p.raised), c(p.line), fg_col)
            };
            self.draw_pill_btn(
                surf,
                rect,
                lbl,
                bg,
                border,
                fg,
                if active { Weight::Bold } else { Weight::Regular },
                11,
            );
        }
    }

    fn draw_filter_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(FILTER_BAR_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(0, FILTER_BAR_RECT.bottom - 1, WIN_W, FILTER_BAR_RECT.bottom),
            c(p.line),
        );

        // Search box + clear button
        self.draw_textbox(
            surf,
            layout::search_input_rect(),
            &self.doc.search_query,
            "Filter: text, *wildcard*, !negate  (/)",
            self.doc.focus == FocusField::Search,
            p,
        );
        let clr_hov = self.hover == Some(UiTarget::ClearSearch);
        self.draw_pill_btn(
            surf,
            layout::clear_search_rect(),
            "Clr",
            if clr_hov { blend(c(p.raised), c(p.accent), 20, 100) } else { c(p.raised) },
            if clr_hov { c(p.accent) } else { c(p.line) },
            if self.doc.search_query.is_empty() { c(p.muted) } else { c(p.text) },
            Weight::Regular,
            11,
        );

        // Severity ALL pill
        let all_on = self.doc.severity_mask == Severity::ALL_MASK;
        let all_lbl = format!("ALL {}", self.doc.severity_total_facet);
        let all_hov = self.hover == Some(UiTarget::SevAll);
        self.draw_pill_btn(
            surf,
            layout::sev_all_rect(),
            &all_lbl,
            if all_on { c(p.selection) } else if all_hov { c(p.raised) } else { c(p.inset) },
            if all_on { COL_CYAN } else { c(p.line) },
            if all_on { c(p.on_selection) } else { c(p.muted) },
            Weight::Bold,
            11,
        );

        // Individual severity toggle pills with colored dot + exact live count
        for sev in Severity::ALL {
            let i = sev.index();
            let rect = layout::sev_pill_rect(i);
            let enabled = self.doc.severity_enabled(sev);
            let hovered = self.hover == Some(UiTarget::SevLevel(i));
            let col = severity_color(sev);
            let tint = severity_tint(sev);
            let bg = if enabled {
                if hovered { blend(tint, col, 22, 100) } else { tint }
            } else if hovered {
                c(p.raised)
            } else {
                c(p.inset)
            };
            let border = if enabled { col } else { c(p.line) };
            let fg = if enabled { col } else { c(p.muted) };

            surf.fill_rounded_rect(rect, 5, bg);
            surf.draw_rounded_outline(rect, 5, border);

            // Colored dot indicator
            let dot_col = if enabled { col } else { blend(c(p.muted), col, 35, 100) };
            surf.fill_rounded_rect(Rect::from_xywh(rect.left + 6, rect.top + 9, 7, 7), 3, dot_col);

            let txt = format!("{} {}", sev.short(), self.doc.severity_counts[i]);
            let clip = Rect::new(rect.left + 16, rect.top + 1, rect.right - 4, rect.bottom - 1);
            let safe = fit_text_ellipsis(Weight::Bold, 11, &txt, (rect.width() - 20).max(8));
            fonts::draw_text(
                surf,
                &self.font,
                if enabled { Weight::Bold } else { Weight::Regular },
                11,
                rect.left + 17,
                rect.top + 6,
                &safe,
                fg,
                clip,
            );
        }

        // Sub-row 2b: Service label + 6 Service filter pills
        let svc_lbl_rect = Rect::from_xywh(8, 104, 52, 24);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            10,
            110,
            "Service:",
            c(p.muted),
            svc_lbl_rect,
        );

        let svc_all_on = self.doc.service_filter.is_none();
        self.draw_pill_btn(
            surf,
            layout::svc_all_rect(),
            "All",
            if svc_all_on { c(p.selection) } else { c(p.inset) },
            if svc_all_on { COL_CYAN } else { c(p.line) },
            if svc_all_on { c(p.on_selection) } else { c(p.muted) },
            if svc_all_on { Weight::Bold } else { Weight::Regular },
            11,
        );

        for i in 0..SERVICE_SLOT_COUNT {
            let name = &self.doc.service_slots[i];
            let rect = layout::svc_pill_rect(i);
            let active = self
                .doc
                .service_filter
                .as_deref()
                .map(|s| s.eq_ignore_ascii_case(name))
                .unwrap_or(false);
            let hov = self.hover == Some(UiTarget::SvcSlot(i));
            let (bg, border, fg) = if active {
                (blend(c(p.inset), COL_CYAN, 32, 100), COL_CYAN, COL_CYAN)
            } else if hov {
                (c(p.raised), c(p.accent), c(p.text))
            } else {
                (c(p.inset), c(p.line), c(p.text))
            };
            self.draw_pill_btn(
                surf,
                rect,
                name,
                bg,
                border,
                fg,
                if active { Weight::Bold } else { Weight::Regular },
                11,
            );
        }

        // Format mix summary chip
        let fmt_rect = layout::format_summary_rect();
        let fmt_txt = format!(
            "JSONL:{}  SYS:{}  COM2:{}",
            self.doc.format_counts[0], self.doc.format_counts[1], self.doc.format_counts[2]
        );
        let safe_fmt = fit_text_ellipsis(Weight::Regular, 11, &fmt_txt, fmt_rect.width() - 6);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            fmt_rect.left + 4,
            fmt_rect.top + 6,
            &safe_fmt,
            c(p.muted),
            fmt_rect,
        );

        // Time bucket clear / status pill
        let bkt_active = self.doc.selected_bucket.is_some();
        let bkt_lbl = match self.doc.selected_bucket {
            Some(b) => format!("Clear Bin {}", b + 1),
            None => String::from("All Buckets"),
        };
        self.draw_pill_btn(
            surf,
            layout::clear_bucket_rect(),
            &bkt_lbl,
            if bkt_active { blend(c(p.inset), COL_WARN, 30, 100) } else { c(p.inset) },
            if bkt_active { COL_WARN } else { c(p.line) },
            if bkt_active { COL_WARN } else { c(p.muted) },
            if bkt_active { Weight::Bold } else { Weight::Regular },
            11,
        );
    }

    fn draw_kpi_card(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        title: &str,
        value: &str,
        stripe: Color,
        val_col: Color,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rounded_rect(rect, 5, c(p.inset));
        surf.draw_rounded_outline(rect, 5, c(p.line));
        surf.fill_rounded_rect(
            Rect::from_xywh(rect.left + 2, rect.top + 4, 3, rect.height() - 8),
            1,
            stripe,
        );
        let title_clip = Rect::new(rect.left + 9, rect.top + 2, rect.right - 5, rect.top + 18);
        let safe_t = fit_text_ellipsis(Weight::Regular, 10, title, title_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            title_clip.left,
            rect.top + 4,
            &safe_t,
            c(p.muted),
            title_clip,
        );
        let val_clip = Rect::new(rect.left + 9, rect.top + 18, rect.right - 5, rect.bottom - 2);
        let safe_v = fit_text_ellipsis(Weight::Bold, 12, value, val_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            val_clip.left,
            rect.top + 20,
            &safe_v,
            val_col,
            val_clip,
        );
    }

    fn draw_timeline_and_anomalies(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
    ) {
        surf.fill_rect(TIMELINE_PANEL_RECT, blend(c(p.bar), c(p.surface), 45, 100));
        surf.fill_rect(
            Rect::new(0, TIMELINE_PANEL_RECT.bottom - 1, WIN_W, TIMELINE_PANEL_RECT.bottom),
            c(p.line),
        );

        let anom = &self.doc.anomaly;
        let has_err = anom.error_count > 0;
        let burst_col = if has_err { COL_ERROR } else { COL_INFO };
        let svc_col = if has_err { COL_FATAL } else { COL_INFO };
        let lat_col = match anom.p95_latency_ms {
            Some(v) if v >= 500 => COL_ERROR,
            Some(v) if v >= 200 => COL_WARN,
            Some(_) => COL_INFO,
            None => c(p.muted),
        };
        let err_rate_val = format!(
            "{} ({}/{})",
            anom.error_rate_str(),
            anom.error_count,
            anom.total_matching
        );

        self.draw_kpi_card(
            surf,
            layout::kpi_burst_rect(),
            "ERROR BURST",
            &anom.peak_burst_str(),
            burst_col,
            burst_col,
            p,
        );
        self.draw_kpi_card(
            surf,
            layout::kpi_service_rect(),
            "TOP FAILING SERVICE",
            &anom.top_service_str(),
            svc_col,
            if has_err { COL_ERROR } else { c(p.text) },
            p,
        );
        self.draw_kpi_card(
            surf,
            layout::kpi_latency_rect(),
            "LATENCY p50 / p95",
            &anom.latency_str(),
            lat_col,
            lat_col,
            p,
        );
        self.draw_kpi_card(
            surf,
            layout::kpi_errrate_rect(),
            "ERROR RATE",
            &err_rate_val,
            if anom.error_rate_tenths >= 100 { COL_ERROR } else { COL_INFO },
            if anom.error_rate_tenths >= 100 { COL_WARN } else { COL_INFO },
            p,
        );

        // Right card: 16-Bucket Stacked Severity Timeline Histogram
        let hc = layout::hist_card_rect();
        surf.fill_rounded_rect(hc, 6, c(p.inset));
        surf.draw_rounded_outline(hc, 6, c(p.line));

        // Header + compact severity legend
        let title_clip = Rect::new(hc.left + 8, hc.top + 2, hc.left + 320, hc.top + 17);
        let hist_title = match self.doc.selected_bucket {
            Some(b) => format!("TIMELINE HISTOGRAM · BIN {} ISOLATED", b + 1),
            None => String::from("TIMELINE HISTOGRAM (16 BINS · CLICK TO ISOLATE)"),
        };
        let safe_ht = fit_text_ellipsis(Weight::Bold, 10, &hist_title, title_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            10,
            hc.left + 8,
            hc.top + 4,
            &safe_ht,
            c(p.muted),
            title_clip,
        );

        let legend: [(&str, Color); 5] = [
            ("FTL", COL_FATAL),
            ("ERR", COL_ERROR),
            ("WRN", COL_WARN),
            ("INF", COL_INFO),
            ("DBG", COL_DEBUG),
        ];
        let mut lx = hc.right - 226;
        for (name, col) in legend {
            surf.fill_rounded_rect(Rect::from_xywh(lx, hc.top + 6, 6, 6), 2, col);
            let lclip = Rect::from_xywh(lx + 8, hc.top + 2, 34, 15);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                10,
                lx + 8,
                hc.top + 4,
                name,
                c(p.muted),
                lclip,
            );
            lx += 44;
        }

        // Subtle mid gridline and bottom baseline
        let baseline_y = 212;
        let top_bar_y = 161;
        let max_bar_h = baseline_y - top_bar_y; // 51 px
        let mid_y = top_bar_y + max_bar_h / 2;
        surf.fill_rect(
            Rect::new(hc.left + 8, mid_y, hc.right - 8, mid_y + 1),
            blend(c(p.inset), c(p.line), 35, 100),
        );
        surf.fill_rect(
            Rect::new(hc.left + 8, baseline_y, hc.right - 8, baseline_y + 1),
            c(p.line),
        );

        let max_total = self
            .doc
            .buckets
            .iter()
            .map(|b| b.total())
            .max()
            .unwrap_or(1)
            .max(1);

        // Draw 16 clickable stacked columns (bottom -> top: DEBUG, INFO, WARN, ERROR, FATAL)
        let stack_order = [
            Severity::Debug,
            Severity::Info,
            Severity::Warn,
            Severity::Error,
            Severity::Fatal,
        ];

        for i in 0..HIST_BUCKETS {
            let br = layout::bucket_rect(i);
            let b = self.doc.buckets[i];
            let is_sel = self.doc.selected_bucket == Some(i);
            let is_hov = self.hover == Some(UiTarget::Bucket(i));
            let dimmed = self.doc.selected_bucket.is_some() && !is_sel;

            if is_sel {
                surf.fill_rounded_rect(br, 4, blend(c(p.inset), COL_CYAN, 22, 100));
                surf.draw_rounded_outline(br, 4, COL_CYAN);
            } else if is_hov {
                surf.fill_rounded_rect(br, 4, blend(c(p.inset), c(p.raised), 65, 100));
                surf.draw_rounded_outline(br, 4, c(p.line));
            }

            // Peak error burst beacon bar at top of column
            if self.doc.anomaly.peak_burst_bucket == Some(i)
                && self.doc.anomaly.peak_burst_errors > 0
            {
                surf.fill_rect(
                    Rect::from_xywh(br.left + 5, br.top + 1, br.width() - 10, 2),
                    COL_ERROR,
                );
            }

            let tot = b.total();
            if tot > 0 {
                let target_h = (((tot * max_bar_h as usize) + max_total - 1) / max_total)
                    .clamp(4, max_bar_h as usize) as i32;
                let mut cur_bottom = baseline_y;

                // Count non-zero segments to guarantee visibility for small FATAL/ERROR slivers
                for (si, &sev) in stack_order.iter().enumerate() {
                    let cnt = b.count(sev);
                    if cnt == 0 {
                        continue;
                    }
                    let is_last_nonzero = stack_order[si + 1..].iter().all(|&s| b.count(s) == 0);
                    let raw_h = ((cnt as i32 * target_h) + (tot as i32 / 2)) / (tot as i32);
                    let mut seg_h = raw_h.max(2);
                    let min_top = baseline_y - target_h;
                    if is_last_nonzero {
                        seg_h = (cur_bottom - min_top).max(2);
                    }
                    let seg_top = (cur_bottom - seg_h).max(top_bar_y);
                    if seg_top < cur_bottom {
                        let base_col = severity_color(sev);
                        let col = if dimmed {
                            blend(c(p.inset), base_col, 42, 100)
                        } else {
                            base_col
                        };
                        surf.fill_rect(
                            Rect::new(br.left + 4, seg_top, br.right - 4, cur_bottom),
                            col,
                        );
                        cur_bottom = seg_top;
                    }
                }
            }
        }

        // Time axis labels (start, mid, end)
        let (t_min, t_max) = self.doc.bucket_span;
        let t_mid = t_min.saturating_add(t_max.saturating_sub(t_min) / 2);
        let s_start = format_axis_time(t_min, self.doc.all_relative_ts);
        let s_mid = format_axis_time(t_mid, self.doc.all_relative_ts);
        let s_end = format_axis_time(t_max, self.doc.all_relative_ts);

        let axis_clip = Rect::new(hc.left + 6, 213, hc.right - 6, hc.bottom);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            hc.left + 8,
            214,
            &s_start,
            c(p.muted),
            axis_clip,
        );
        let mw = fonts::text_width(Weight::Regular, 10, &s_mid);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            hc.left + (hc.width() - mw) / 2,
            214,
            &s_mid,
            c(p.muted),
            axis_clip,
        );
        let ew = fonts::text_width(Weight::Regular, 10, &s_end);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            hc.right - ew - 8,
            214,
            &s_end,
            c(p.muted),
            axis_clip,
        );
    }

    fn draw_log_table(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(LOG_PANE_RECT, c(p.inset));
        surf.fill_rect(
            Rect::new(LOG_PANE_RECT.right - 1, LOG_PANE_RECT.top, LOG_PANE_RECT.right, LOG_PANE_RECT.bottom),
            c(p.line),
        );

        // Column header strip
        let hdr = layout::log_header_rect();
        surf.fill_rounded_rect(hdr, 4, c(p.bar));
        surf.draw_rounded_outline(hdr, 4, c(p.line));
        let cols: [(i32, i32, &str); 6] = [
            (COL_MARK_X, COL_MARK_W, "#"),
            (COL_TIME_X, COL_TIME_W, "TIME"),
            (COL_LVL_X, COL_LVL_W, "LVL"),
            (COL_SVC_X, COL_SVC_W, "SERVICE"),
            (COL_LAT_X, COL_LAT_W, "LAT"),
            (COL_MSG_X, COL_MSG_W, "MESSAGE"),
        ];
        for (cx, cw, title) in cols {
            let clip = Rect::from_xywh(cx, hdr.top + 2, cw, hdr.height() - 4);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                cx,
                hdr.top + 5,
                title,
                c(p.muted),
                clip,
            );
        }

        let vis = self.doc.visible_rows_count();
        if vis == 0 {
            let empty_rect = Rect::from_xywh(24, 340, 510, 44);
            let msg = "No log events match the active filters — click Reset or ALL.";
            let safe = fit_text_ellipsis(Weight::Regular, 12, msg, empty_rect.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                empty_rect.left,
                empty_rect.top,
                &safe,
                c(p.muted),
                empty_rect,
            );
        } else {
            for r in 0..vis {
                let entry_idx = self.doc.filtered_indices[self.doc.list_scroll + r];
                let e = &self.doc.entries[entry_idx];
                let rr = layout::log_row_rect(r);
                let is_sel = self.doc.selected_entry_id == Some(e.id);
                let is_hov = self.hover == Some(UiTarget::LogRow(r));

                let row_bg = if is_sel {
                    blend(c(p.inset), COL_CYAN, 24, 100)
                } else if is_hov {
                    c(p.raised)
                } else if e.level == Severity::Fatal {
                    blend(c(p.inset), COL_FATAL_BG, 55, 100)
                } else if e.level == Severity::Error {
                    blend(c(p.inset), COL_ERROR_BG, 45, 100)
                } else if r % 2 == 1 {
                    blend(c(p.inset), c(p.surface), 40, 100)
                } else {
                    c(p.inset)
                };

                surf.fill_rounded_rect(rr, 3, row_bg);
                if is_sel {
                    surf.draw_rounded_outline(rr, 3, COL_CYAN);
                    surf.fill_rect(Rect::from_xywh(rr.left + 1, rr.top + 2, 3, rr.height() - 4), COL_CYAN);
                }

                // 1. Line # / Bookmark indicator
                let mark_txt = if e.bookmarked {
                    format!("*{}", e.id)
                } else {
                    format!("{}", e.id)
                };
                let mark_clip = Rect::from_xywh(COL_MARK_X, rr.top + 2, COL_MARK_W, rr.height() - 4);
                let safe_m = fit_text_ellipsis(Weight::Bold, 10, &mark_txt, COL_MARK_W);
                fonts::draw_text(
                    surf,
                    &self.font,
                    if e.bookmarked { Weight::Bold } else { Weight::Regular },
                    10,
                    COL_MARK_X,
                    rr.top + 6,
                    &safe_m,
                    if e.bookmarked { COL_GOLD } else { c(p.muted) },
                    mark_clip,
                );

                // 2. Timestamp
                let time_clip = Rect::from_xywh(COL_TIME_X, rr.top + 2, COL_TIME_W, rr.height() - 4);
                let safe_t = fit_text_ellipsis(Weight::Regular, 11, &e.ts_display, COL_TIME_W);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    11,
                    COL_TIME_X,
                    rr.top + 5,
                    &safe_t,
                    if e.format == LogFormat::KernelCom2 { COL_TEAL } else { c(p.muted) },
                    time_clip,
                );

                // 3. Severity pill badge
                let badge = Rect::from_xywh(COL_LVL_X, rr.top + 3, 38, 17);
                let sc = severity_color(e.level);
                let st = severity_tint(e.level);
                surf.fill_rounded_rect(badge, 4, if e.level == Severity::Fatal { sc } else { st });
                surf.draw_rounded_outline(badge, 4, sc);
                let bw = fonts::text_width(Weight::Bold, 10, e.level.short());
                let bx = badge.left + ((badge.width() - bw) / 2).max(2);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    10,
                    bx,
                    badge.top + 3,
                    e.level.short(),
                    if e.level == Severity::Fatal { COL_INK_DARK } else { sc },
                    badge,
                );

                // 4. Service name
                let svc_clip = Rect::from_xywh(COL_SVC_X, rr.top + 2, COL_SVC_W, rr.height() - 4);
                let safe_s = fit_text_ellipsis(Weight::Bold, 11, &e.service, COL_SVC_W);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    11,
                    COL_SVC_X,
                    rr.top + 5,
                    &safe_s,
                    c(p.accent),
                    svc_clip,
                );

                // 5. Latency
                let lat_clip = Rect::from_xywh(COL_LAT_X, rr.top + 2, COL_LAT_W, rr.height() - 4);
                let (lat_txt, lat_col) = match e.latency_ms {
                    Some(ms) if ms >= 500 => (format!("{ms}ms"), COL_ERROR),
                    Some(ms) if ms >= 200 => (format!("{ms}ms"), COL_WARN),
                    Some(ms) => (format!("{ms}ms"), COL_INFO),
                    None => (String::from("--"), c(p.muted)),
                };
                let safe_l = fit_text_ellipsis(Weight::Regular, 10, &lat_txt, COL_LAT_W);
                fonts::draw_text(
                    surf,
                    &self.font,
                    if e.latency_ms.unwrap_or(0) >= 200 { Weight::Bold } else { Weight::Regular },
                    10,
                    COL_LAT_X,
                    rr.top + 6,
                    &safe_l,
                    lat_col,
                    lat_clip,
                );

                // 6. Message
                let msg_clip = Rect::from_xywh(COL_MSG_X, rr.top + 2, COL_MSG_W, rr.height() - 4);
                let safe_msg = fit_text_ellipsis(Weight::Regular, 11, &e.message, COL_MSG_W);
                let msg_col = if is_sel {
                    c(p.text)
                } else if e.level.is_error_or_fatal() {
                    blend(c(p.text), COL_ERROR, 25, 100)
                } else {
                    c(p.text)
                };
                fonts::draw_text(
                    surf,
                    &self.font,
                    if is_sel { Weight::Bold } else { Weight::Regular },
                    11,
                    COL_MSG_X,
                    rr.top + 5,
                    &safe_msg,
                    msg_col,
                    msg_clip,
                );
            }
        }

        // Scroll buttons & proportional thumb
        let can_up = self.doc.list_scroll > 0;
        let can_down = self.doc.list_scroll + vis < self.doc.filtered_indices.len();
        self.draw_pill_btn(
            surf,
            layout::scroll_up_rect(),
            "^",
            if self.hover == Some(UiTarget::ScrollUp) { c(p.raised) } else { c(p.bar) },
            c(p.line),
            if can_up { c(p.text) } else { c(p.muted) },
            Weight::Bold,
            11,
        );
        self.draw_pill_btn(
            surf,
            layout::scroll_down_rect(),
            "v",
            if self.hover == Some(UiTarget::ScrollDown) { c(p.raised) } else { c(p.bar) },
            c(p.line),
            if can_down { c(p.text) } else { c(p.muted) },
            Weight::Bold,
            11,
        );

        let track = layout::scroll_track_rect();
        surf.fill_rounded_rect(track, 4, c(p.bar));
        let total = self.doc.filtered_indices.len().max(1);
        let th = ((track.height() as usize * VISIBLE_LOG_ROWS.min(total)) / total)
            .clamp(22, track.height() as usize) as i32;
        let max_scroll = total.saturating_sub(VISIBLE_LOG_ROWS).max(1);
        let travel = (track.height() - th).max(0);
        let thumb_y = track.top + ((self.doc.list_scroll.min(max_scroll) as i32 * travel) / max_scroll as i32);
        surf.fill_rounded_rect(
            Rect::from_xywh(track.left + 3, thumb_y, track.width() - 6, th),
            4,
            blend(c(p.line), COL_CYAN, 40, 100),
        );
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.surface));

        // Header bar
        let hdr = layout::inspector_header_rect();
        surf.fill_rounded_rect(hdr, 5, c(p.bar));
        surf.draw_rounded_outline(hdr, 5, c(p.line));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            hdr.left + 8,
            hdr.top + 8,
            "EVENT INSPECTOR",
            c(p.text),
            Rect::from_xywh(hdr.left + 6, hdr.top + 2, 130, hdr.height() - 4),
        );

        if let Some(e) = self.doc.selected_entry() {
            // Format badge + line ID
            let fcol = format_color(e.format);
            let frect = Rect::from_xywh(hdr.right - 108, hdr.top + 5, 56, 18);
            surf.fill_rounded_rect(frect, 4, blend(c(p.inset), fcol, 24, 100));
            surf.draw_rounded_outline(frect, 4, fcol);
            let fw = fonts::text_width(Weight::Bold, 10, e.format.badge());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                frect.left + ((frect.width() - fw) / 2).max(2),
                frect.top + 4,
                e.format.badge(),
                fcol,
                frect,
            );

            let id_txt = format!("#{}", e.id);
            let id_clip = Rect::from_xywh(hdr.right - 48, hdr.top + 4, 44, 20);
            let safe_id = fit_text_ellipsis(Weight::Bold, 11, &id_txt, id_clip.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                id_clip.left + 4,
                hdr.top + 8,
                &safe_id,
                if e.bookmarked { COL_GOLD } else { c(p.muted) },
                id_clip,
            );
        }

        // Summary card
        let sum = layout::inspector_summary_rect();
        surf.fill_rounded_rect(sum, 5, c(p.inset));
        surf.draw_rounded_outline(sum, 5, c(p.line));
        if let Some(e) = self.doc.selected_entry() {
            let sc = severity_color(e.level);
            let st = severity_tint(e.level);
            // Severity pill
            let sp = Rect::from_xywh(sum.left + 8, sum.top + 6, 48, 18);
            surf.fill_rounded_rect(sp, 4, st);
            surf.draw_rounded_outline(sp, 4, sc);
            let sw = fonts::text_width(Weight::Bold, 10, e.level.label());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                sp.left + ((sp.width() - sw) / 2).max(2),
                sp.top + 4,
                e.level.label(),
                sc,
                sp,
            );

            // Service + timestamp + latency
            let meta = match e.latency_ms {
                Some(ms) => format!("{} · {} · {ms}ms", e.service, e.ts_display),
                None => format!("{} · {}", e.service, e.ts_display),
            };
            let mclip = Rect::new(sp.right + 6, sum.top + 5, sum.right - 8, sum.top + 24);
            let safe_meta = fit_text_ellipsis(Weight::Bold, 11, &meta, mclip.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                mclip.left,
                sum.top + 8,
                &safe_meta,
                c(p.text),
                mclip,
            );

            // Message headline
            let hclip = Rect::new(sum.left + 8, sum.top + 27, sum.right - 8, sum.bottom - 4);
            let safe_h = fit_text_ellipsis(Weight::Regular, 11, &e.message, hclip.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                hclip.left,
                sum.top + 29,
                &safe_h,
                blend(c(p.text), sc, 25, 100),
                hclip,
            );
        } else {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                sum.left + 10,
                sum.top + 18,
                "No event selected",
                c(p.muted),
                sum,
            );
        }

        // Inspector Tabs + quick jump buttons
        let is_fields = self.doc.inspector_tab == InspectorTab::Fields;
        self.draw_pill_btn(
            surf,
            layout::tab_fields_rect(),
            "Fields",
            if is_fields { c(p.selection) } else { c(p.inset) },
            if is_fields { COL_CYAN } else { c(p.line) },
            if is_fields { c(p.on_selection) } else { c(p.muted) },
            if is_fields { Weight::Bold } else { Weight::Regular },
            11,
        );
        self.draw_pill_btn(
            surf,
            layout::tab_raw_rect(),
            "Raw & Ctx",
            if !is_fields { c(p.selection) } else { c(p.inset) },
            if !is_fields { COL_CYAN } else { c(p.line) },
            if !is_fields { c(p.on_selection) } else { c(p.muted) },
            if !is_fields { Weight::Bold } else { Weight::Regular },
            11,
        );
        self.draw_pill_btn(
            surf,
            layout::prev_error_rect(),
            "<Err",
            if self.hover == Some(UiTarget::PrevError) { c(p.raised) } else { c(p.inset) },
            c(p.line),
            COL_ERROR,
            Weight::Bold,
            10,
        );
        self.draw_pill_btn(
            surf,
            layout::next_bookmark_rect(),
            "*>",
            if self.hover == Some(UiTarget::NextBookmark) { c(p.raised) } else { c(p.inset) },
            c(p.line),
            COL_GOLD,
            Weight::Bold,
            10,
        );

        // Inspector Body
        let body = layout::inspector_body_rect();
        surf.fill_rounded_rect(body, 5, c(p.inset));
        surf.draw_rounded_outline(body, 5, c(p.line));

        let Some(e) = self.doc.selected_entry() else {
            return;
        };

        if is_fields {
            // Structured Key/Value rows (up to 7 rows) + Raw Preview footer
            let mut rows: Vec<(String, String)> = Vec::new();
            rows.push((String::from("format"), String::from(e.format.badge())));
            if let Some(ms) = e.latency_ms {
                rows.push((String::from("latency_ms"), format!("{ms} ms")));
            }
            for f in &e.fields {
                if f.key.eq_ignore_ascii_case("msg")
                    || f.key.eq_ignore_ascii_case("message")
                    || f.key.eq_ignore_ascii_case("latency_ms")
                {
                    continue;
                }
                rows.push((f.key.clone(), f.value.clone()));
            }
            if e.bookmarked {
                rows.push((String::from("bookmark"), String::from("starred")));
            }

            let max_kv = 7usize;
            for (idx, (k, v)) in rows.iter().take(max_kv).enumerate() {
                let ry = body.top + 4 + (idx as i32) * 20;
                let row_r = Rect::from_xywh(body.left + 4, ry, body.width() - 8, 19);
                if idx % 2 == 1 {
                    surf.fill_rounded_rect(row_r, 3, blend(c(p.inset), c(p.surface), 50, 100));
                }
                let k_clip = Rect::from_xywh(row_r.left + 4, row_r.top + 1, 88, 17);
                let safe_k = fit_text_ellipsis(Weight::Bold, 11, k, k_clip.width());
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    11,
                    k_clip.left,
                    row_r.top + 3,
                    &safe_k,
                    COL_CYAN,
                    k_clip,
                );

                let v_clip = Rect::from_xywh(row_r.left + 96, row_r.top + 1, row_r.width() - 100, 17);
                let safe_v = fit_text_ellipsis(Weight::Regular, 11, v, v_clip.width());
                let v_col = if k == "err_code" || k == "status" && (v.starts_with('5') || v.starts_with('4')) {
                    COL_ERROR
                } else if k == "latency_ms" {
                    COL_WARN
                } else {
                    c(p.text)
                };
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    11,
                    v_clip.left,
                    row_r.top + 3,
                    &safe_v,
                    v_col,
                    v_clip,
                );
            }

            // Raw line footer preview (strictly wrapped, 2 lines)
            let raw_box = Rect::new(body.left + 5, body.bottom - 52, body.right - 5, body.bottom - 5);
            surf.fill_rounded_rect(raw_box, 4, c(p.bar));
            surf.draw_rounded_outline(raw_box, 4, c(p.line));
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                raw_box.left + 6,
                raw_box.top + 3,
                "RAW LINE",
                c(p.muted),
                Rect::new(raw_box.left + 4, raw_box.top + 1, raw_box.right - 4, raw_box.top + 15),
            );
            let wrapped = wrap_text_lines(Weight::Regular, 10, &e.raw, raw_box.width() - 12, 2);
            for (li, line) in wrapped.iter().enumerate() {
                let ly = raw_box.top + 17 + (li as i32) * 14;
                let lclip = Rect::from_xywh(raw_box.left + 6, ly, raw_box.width() - 12, 14);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    10,
                    raw_box.left + 6,
                    ly,
                    line,
                    c(p.text),
                    lclip,
                );
            }
        } else {
            // Raw & Context tab
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                body.left + 8,
                body.top + 6,
                "RAW PAYLOAD",
                COL_CYAN,
                Rect::from_xywh(body.left + 6, body.top + 4, 140, 14),
            );
            let wrapped = wrap_text_lines(Weight::Regular, 10, &e.raw, body.width() - 16, 5);
            for (li, line) in wrapped.iter().enumerate() {
                let ly = body.top + 22 + (li as i32) * 15;
                let lclip = Rect::from_xywh(body.left + 8, ly, body.width() - 16, 15);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    10,
                    body.left + 8,
                    ly,
                    line,
                    c(p.text),
                    lclip,
                );
            }

            // Surrounding context (-1 / 0 / +1)
            let ctx_top = body.top + 104;
            surf.fill_rect(
                Rect::new(body.left + 6, ctx_top, body.right - 6, ctx_top + 1),
                c(p.line),
            );
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                body.left + 8,
                ctx_top + 5,
                "CONTEXT (-1 / 0 / +1)",
                c(p.muted),
                Rect::from_xywh(body.left + 6, ctx_top + 3, 180, 14),
            );
            let ctx_lines = self.doc.context_around_selected();
            for (ci, (delta, ce)) in ctx_lines.iter().enumerate() {
                let cy = ctx_top + 22 + (ci as i32) * 23;
                let cr = Rect::from_xywh(body.left + 6, cy, body.width() - 12, 20);
                if *delta == 0 {
                    surf.fill_rounded_rect(cr, 3, blend(c(p.inset), COL_CYAN, 20, 100));
                }
                let tag = if *delta < 0 {
                    "-1"
                } else if *delta > 0 {
                    "+1"
                } else {
                    " >"
                };
                let txt = format!("{tag} #{} [{}] {}: {}", ce.id, ce.level.short(), ce.service, ce.message);
                let safe = fit_text_ellipsis(Weight::Regular, 10, &txt, cr.width() - 8);
                fonts::draw_text(
                    surf,
                    &self.font,
                    if *delta == 0 { Weight::Bold } else { Weight::Regular },
                    10,
                    cr.left + 4,
                    cr.top + 4,
                    &safe,
                    if *delta == 0 { c(p.text) } else { severity_color(ce.level) },
                    cr,
                );
            }
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1),
            c(p.line),
        );
        let right_meta = format!(
            "{}/{} events  |  {}  |  B:Mark  E:NextErr  /:Find",
            self.doc.filtered_indices.len(),
            self.doc.entries.len(),
            self.doc.source_name
        );
        let rw = fonts::text_width(Weight::Regular, 11, &right_meta).min(380);
        let right_x = (WIN_W - rw - 10).max(460);
        let left_max = (right_x - 18).max(120);

        let left_safe = fit_text_ellipsis(Weight::Regular, 11, &self.doc.status, left_max);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            10,
            STATUS_RECT.top + 6,
            &left_safe,
            c(p.text),
            Rect::from_xywh(8, STATUS_RECT.top + 2, left_max + 2, STATUS_RECT.height() - 4),
        );

        let right_safe = fit_text_ellipsis(Weight::Regular, 11, &right_meta, WIN_W - right_x - 8);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            right_x,
            STATUS_RECT.top + 6,
            &right_safe,
            c(p.muted),
            Rect::from_xywh(right_x, STATUS_RECT.top + 2, WIN_W - right_x - 6, STATUS_RECT.height() - 4),
        );
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let theme = desktop_theme();
        let p = theme.palette();
        {
            let mut surf = client.surface_mut(win);
            widgets::draw_window_frame(
                &mut surf,
                &self.font,
                "LogScope — Structured Log & Anomaly Inspector",
                win.active,
                true,
            );
            self.draw_toolbar(&mut surf, p);
            self.draw_filter_bar(&mut surf, p);
            self.draw_timeline_and_anomalies(&mut surf, p);
            self.draw_log_table(&mut surf, p);
            self.draw_inspector(&mut surf, p);
            self.draw_status_bar(&mut surf, p);
        }
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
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
        "LogScope",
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
                    let prev_focus = app.doc.focus;
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        let ts = now_ms();
                        let nid = match prev_focus {
                            FocusField::Search => NID_SEARCH_INPUT,
                            FocusField::FilePath => NID_PATH_INPUT,
                            FocusField::None => NID_LOG_SCROLL,
                        };
                        app.doc.sem_log.log_human(ts, nid, "key", "LogScope", &app.doc.status);
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    app.flush_ime();
                    let tree = semantic::build_semantic_tree(&app.doc);
                    let mut logger = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("logscope"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut logger,
                        now_ms(),
                        Some(&tree),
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
                    let inner_log = core::mem::replace(&mut app.doc.sem_log, logger);
                    for e in inner_log.entries() {
                        app.doc.sem_log.record(
                            e.ts_ms,
                            e.node_id,
                            e.act_id,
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
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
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
                            if let Some(target) =
                                layout::hit_ui(p.x, p.y, app.doc.visible_rows_count())
                            {
                                app.handle_ui_click(target);
                                redraw = true;
                                publish_sem = true;
                            } else {
                                app.set_focus(FocusField::None);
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
                            let nh = layout::hit_ui(p.x, p.y, app.doc.visible_rows_count());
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
                        if LOG_PANE_RECT.contains_point(p.x, p.y) {
                            let changed = if p.wheel > 0 {
                                app.doc.scroll_list(-3)
                            } else if p.wheel < 0 {
                                app.doc.scroll_list(3)
                            } else {
                                false
                            };
                            if changed {
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_LOG_SCROLL,
                                    "wheel.scroll",
                                    "Log Stream",
                                    &format!("offset={}", app.doc.list_scroll),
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

        if redraw {
            app.draw(&mut client, &mut win, publish_sem);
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
