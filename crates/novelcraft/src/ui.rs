//! NovelCraft — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, warm refined writer's dark-glass + Ivory Paper aesthetic
//! (`desktop_theme().palette()`), CJK-aware `uitk::fonts::text_width` wrapping (zero overflow),
//! live `FieldIme` Korean/English authoring, and full OS-Native Semantic UI.

use alloc::{boxed::Box, format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use studio_io::NativeFs;
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, FieldIme, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::engine::{now_ms, NovelDocument};
use crate::layout::{
    self, UiTarget, BIBLE_DETAIL_RECT, BIBLE_LIST_RECT, BINDER_RECT, EDITOR_PANEL_RECT,
    INSPECTOR_RECT, MAX_MENTION_CHIPS, STATUS_RECT, TOOLBAR_RECT, WIN_H, WIN_W, WIN_X, WIN_Y,
    WORKSPACE_RECT,
};
use crate::model::{
    format_commas, scenes_mentioning_card, BibleKind, EditorTheme, FocusField, NovelMetrics,
    TextMetrics, ViewMode,
};
use crate::semantic::{
    self, NID_APP_CTL, NID_BIBLE_ADD_CHAR, NID_BIBLE_ADD_WORLD, NID_BIBLE_DEL, NID_BIBLE_DN,
    NID_BIBLE_DUP, NID_BIBLE_LIST, NID_BIBLE_MENTION_BASE, NID_BIBLE_NAME, NID_BIBLE_NOTES,
    NID_BIBLE_ROLE, NID_BIBLE_ROW_BASE, NID_BIBLE_TOGGLE_KIND, NID_BIBLE_TRAITS, NID_BIBLE_UP,
    NID_BINDER_ADD, NID_BINDER_DEL, NID_BINDER_DN, NID_BINDER_DUP, NID_BINDER_LIST,
    NID_BINDER_SCENE_BASE, NID_BINDER_SCROLL_DN, NID_BINDER_SCROLL_UP, NID_BINDER_STATUS,
    NID_BINDER_UP, NID_CORK_ADD, NID_CORK_CARD_BASE, NID_CORK_DEL, NID_CORK_DN, NID_CORK_DUP,
    NID_CORK_LIST, NID_CORK_NEXT_PAGE, NID_CORK_OPEN, NID_CORK_PREV_PAGE, NID_CORK_STATUS,
    NID_CORK_STATUS_BASE, NID_CORK_UP, NID_EDITOR_BODY, NID_EDITOR_BREAK, NID_EDITOR_FONT,
    NID_EDITOR_NEXT, NID_EDITOR_PREV, NID_EDITOR_SCROLL_DN, NID_EDITOR_SCROLL_UP,
    NID_EDITOR_STATUS, NID_EDITOR_TITLE, NID_EXPORT_EPUB, NID_EXPORT_MD, NID_EXPORT_PDF,
    NID_FOCUS_MODE, NID_INSP_CH_NEXT, NID_INSP_CH_PREV, NID_INSP_GOAL_DEC, NID_INSP_GOAL_INC,
    NID_INSP_GOAL_SLIDER, NID_INSP_NOTES, NID_INSP_SNAP_RESTORE, NID_INSP_SNAP_SAVE,
    NID_INSP_SYNOPSIS, NID_LOAD, NID_MODE_BASE, NID_REDO, NID_RELOAD_DEMO, NID_SAVE, NID_SNAPSHOT,
    NID_THEME_TOGGLE, NID_UNDO,
};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Mix two RGB colors in pure integer arithmetic (`alpha` out of 255 of `fg` over `bg`).
#[inline]
fn mix_rgb(bg: Color, fg: Color, alpha: u32) -> Color {
    let a = alpha.min(255);
    let inv = 255 - a;
    Color::rgb(
        ((fg.r as u32 * a + bg.r as u32 * inv + 127) / 255) as u8,
        ((fg.g as u32 * a + bg.g as u32 * inv + 127) / 255) as u8,
        ((fg.b as u32 * a + bg.b as u32 * inv + 127) / 255) as u8,
    )
}

const WARM_GOLD: Color = Color::rgb(245, 158, 11);
const WARM_GOLD_SOFT: Color = Color::rgb(251, 191, 36);
const EMERALD: Color = Color::rgb(52, 211, 153);
const ROSE: Color = Color::rgb(244, 63, 94);

/// Measure UTF-8 text via `uitk::fonts::text_width` and truncate cleanly with `...`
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
    while out.ends_with(' ') {
        out.pop();
    }
    out.push_str(ell);
    out
}

/// Fit trailing characters of an actively focused single-line input so the caret end stays visible.
fn fit_text_tail(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let mut start = chars.len();
    let mut out = String::new();
    while start > 0 {
        start -= 1;
        let cand: String = chars[start..].iter().collect();
        if fonts::text_width(weight, px, &cand) > max_w {
            break;
        }
        out = cand;
    }
    out
}

/// CJK + English aware word-wrapping strictly measured by `uitk::fonts::text_width`.
/// Preserves explicit `\n` line breaks and guarantees ZERO horizontal overflow!
fn wrap_multiline_measured(weight: Weight, px: u16, text: &str, max_w: i32) -> Vec<String> {
    let max_w = max_w.max(24);
    let mut out: Vec<String> = Vec::new();
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");

    for raw_line in normalized.split('\n') {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut cur = String::new();
        let mut last_space_byte: Option<usize> = None;

        for ch in raw_line.chars() {
            let prev_len = cur.len();
            cur.push(ch);
            if ch == ' ' {
                last_space_byte = Some(cur.len());
            }
            if fonts::text_width(weight, px, &cur) > max_w && prev_len > 0 {
                if let Some(sp) = last_space_byte {
                    if sp > 0 && sp <= prev_len {
                        let left = String::from(cur[..sp].trim_end());
                        let right = String::from(&cur[sp..]);
                        out.push(left);
                        cur = right;
                        last_space_byte = cur.rfind(' ').map(|i| i + 1);
                        continue;
                    }
                }
                // Break cleanly right before `ch` (handles Korean/CJK runs without spaces)
                cur.truncate(prev_len);
                out.push(cur);
                cur = String::new();
                if ch != ' ' {
                    cur.push(ch);
                }
                last_space_byte = None;
            }
        }
        out.push(cur);
    }

    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Wrap text into at most `max_lines` lines, applying `...` ellipsis on the final line if clipped.
fn wrap_clamped(weight: Weight, px: u16, text: &str, max_w: i32, max_lines: usize) -> Vec<String> {
    if max_lines == 0 {
        return Vec::new();
    }
    let mut lines = wrap_multiline_measured(weight, px, text, max_w);
    if lines.len() > max_lines {
        let last_idx = max_lines - 1;
        let combined = format!("{} {}", lines[last_idx].trim_end(), lines[last_idx + 1].trim_start());
        lines.truncate(max_lines);
        lines[last_idx] = fit_text_ellipsis(weight, px, &combined, max_w);
    }
    lines
}

pub struct App {
    doc: NovelDocument,
    fs: NativeFs,
    font: Font8x16<'static>,
    ime: FieldIme,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    edit_undo_armed: bool,
    semantic_hash: u64,
}

impl App {
    pub fn new() -> Self {
        Self {
            doc: NovelDocument::new(),
            fs: NativeFs::new(),
            font: Font8x16::embedded(),
            ime: FieldIme::default(),
            hover: None,
            win_drag: None,
            edit_undo_armed: true,
            semantic_hash: 0,
        }
    }

    fn flush_ime(&mut self) {
        match self.doc.focus {
            FocusField::SceneTitle => {
                if let Some(sc) = self.doc.active_scene_mut() {
                    self.ime.flush(&mut sc.title);
                }
            }
            FocusField::SceneBody => {
                if let Some(sc) = self.doc.active_scene_mut() {
                    self.ime.flush(&mut sc.body);
                }
            }
            FocusField::Synopsis => {
                if let Some(sc) = self.doc.active_scene_mut() {
                    self.ime.flush(&mut sc.synopsis);
                }
            }
            FocusField::AuthorNotes => {
                if let Some(sc) = self.doc.active_scene_mut() {
                    self.ime.flush(&mut sc.notes);
                }
            }
            FocusField::BibleName => {
                if let Some(c) = self.doc.active_card_mut() {
                    self.ime.flush(&mut c.name);
                }
            }
            FocusField::BibleRole => {
                if let Some(c) = self.doc.active_card_mut() {
                    self.ime.flush(&mut c.role);
                }
            }
            FocusField::BibleTraits => {
                if let Some(c) = self.doc.active_card_mut() {
                    self.ime.flush(&mut c.traits);
                }
            }
            FocusField::BibleNotes => {
                if let Some(c) = self.doc.active_card_mut() {
                    self.ime.flush(&mut c.notes);
                }
            }
            FocusField::None => {
                let mut sink = String::new();
                self.ime.flush(&mut sink);
            }
        }
        self.edit_undo_armed = true;
    }

    fn set_focus(&mut self, next: FocusField) {
        if self.doc.focus != next {
            self.flush_ime();
            self.doc.focus = next;
            self.edit_undo_armed = true;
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
            "novelcraft",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn focus_node_id(field: FocusField) -> (u32, &'static str) {
        match field {
            FocusField::SceneTitle => (NID_EDITOR_TITLE, "Scene Title"),
            FocusField::SceneBody => (NID_EDITOR_BODY, "Manuscript Editor"),
            FocusField::Synopsis => (NID_INSP_SYNOPSIS, "Scene Synopsis"),
            FocusField::AuthorNotes => (NID_INSP_NOTES, "Author Notes"),
            FocusField::BibleName => (NID_BIBLE_NAME, "Dossier Name"),
            FocusField::BibleRole => (NID_BIBLE_ROLE, "Dossier Role"),
            FocusField::BibleTraits => (NID_BIBLE_TRAITS, "Dossier Traits"),
            FocusField::BibleNotes => (NID_BIBLE_NOTES, "Bible Notes"),
            FocusField::None => (NID_APP_CTL, "NovelCraft"),
        }
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::EditorTitle => {
                self.set_focus(FocusField::SceneTitle);
                self.doc.status = String::from("Editing scene title (Enter=done, Tab=body)");
                self.doc.sem_log.log_human(ts, NID_EDITOR_TITLE, "focus", "Scene Title", "editing");
                return;
            }
            UiTarget::EditorBody => {
                self.set_focus(FocusField::SceneBody);
                self.doc.sem_log.log_human(ts, NID_EDITOR_BODY, "focus", "Manuscript Editor", "editing");
                return;
            }
            UiTarget::InspSynopsis => {
                self.set_focus(FocusField::Synopsis);
                self.doc.status = String::from("Editing scene synopsis (Esc=done)");
                self.doc.sem_log.log_human(ts, NID_INSP_SYNOPSIS, "focus", "Scene Synopsis", "editing");
                return;
            }
            UiTarget::InspNotes => {
                self.set_focus(FocusField::AuthorNotes);
                self.doc.status = String::from("Editing author notes (Esc=done)");
                self.doc.sem_log.log_human(ts, NID_INSP_NOTES, "focus", "Author Notes", "editing");
                return;
            }
            UiTarget::BibleName => {
                self.set_focus(FocusField::BibleName);
                self.doc.sem_log.log_human(ts, NID_BIBLE_NAME, "focus", "Dossier Name", "editing");
                return;
            }
            UiTarget::BibleRole => {
                self.set_focus(FocusField::BibleRole);
                self.doc.sem_log.log_human(ts, NID_BIBLE_ROLE, "focus", "Dossier Role", "editing");
                return;
            }
            UiTarget::BibleTraits => {
                self.set_focus(FocusField::BibleTraits);
                self.doc.sem_log.log_human(ts, NID_BIBLE_TRAITS, "focus", "Dossier Traits", "editing");
                return;
            }
            UiTarget::BibleNotes => {
                self.set_focus(FocusField::BibleNotes);
                self.doc.sem_log.log_human(ts, NID_BIBLE_NOTES, "focus", "Bible Notes", "editing");
                return;
            }
            _ => {
                self.flush_ime();
            }
        }

        match target {
            UiTarget::ModeTab(i) => {
                let vm = ViewMode::from_index(i);
                self.doc.set_mode(vm);
                self.doc.sem_log.log_human(ts, NID_MODE_BASE + i as u32, "mode", vm.label(), "tab");
            }
            UiTarget::ToggleFocus => {
                self.doc.toggle_focus_mode();
                let state = if self.doc.focus_mode { "on" } else { "off" };
                self.doc.sem_log.log_human(ts, NID_FOCUS_MODE, "toggle", "Focus Mode", state);
            }
            UiTarget::ToggleTheme => {
                self.doc.toggle_editor_theme();
                let key = self.doc.editor_theme.key();
                self.doc.sem_log.log_human(ts, NID_THEME_TOGGLE, "theme", "Editor Theme", key);
            }
            UiTarget::Undo => {
                self.doc.undo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_UNDO, "undo", "Document", &st);
            }
            UiTarget::Redo => {
                self.doc.redo();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_REDO, "redo", "Document", &st);
            }
            UiTarget::Snapshot | UiTarget::InspSnapSave => {
                let nid = if target == UiTarget::Snapshot { NID_SNAPSHOT } else { NID_INSP_SNAP_SAVE };
                self.doc.take_scene_snapshot();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, nid, "snapshot.save", "Scene Snapshot", &st);
            }
            UiTarget::SaveJson => {
                if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                    self.doc.status = format!("Save failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_SAVE, "save", "Project JSON", "ok");
                }
            }
            UiTarget::LoadJson => {
                if let Err(e) = self.doc.load_project_from_fs(&self.fs) {
                    self.doc.status = format!("Load failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_LOAD, "load", "Project JSON", "ok");
                }
            }
            UiTarget::ExportEpub => {
                if let Err(e) = self.doc.export_epub_to_fs(&mut self.fs) {
                    self.doc.status = format!("EPUB export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_EPUB, "export", "EPUB 3", "ok");
                }
            }
            UiTarget::ExportMd => {
                if let Err(e) = self.doc.export_markdown_to_fs(&mut self.fs) {
                    self.doc.status = format!("Markdown export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_MD, "export", "Markdown", "ok");
                }
            }
            UiTarget::ExportPdf => {
                if let Err(e) = self.doc.export_pdf_to_fs(&mut self.fs) {
                    self.doc.status = format!("PDF export failed: {e}");
                } else {
                    self.doc.sem_log.log_human(ts, NID_EXPORT_PDF, "export", "PDF", "ok");
                }
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.doc.sem_log.log_human(ts, NID_RELOAD_DEMO, "demo", "Showcase", "reloaded");
            }

            UiTarget::BinderScene(slot) => {
                let (start, _) = self.doc.visible_binder_range();
                self.doc.select_scene_by_index(start + slot);
                self.doc.focus = FocusField::SceneBody;
                let sid = self.doc.active_scene_id;
                self.doc.sem_log.log_human(
                    ts,
                    NID_BINDER_SCENE_BASE + slot as u32,
                    "select",
                    "Binder Scene",
                    &format!("id={sid}"),
                );
            }
            UiTarget::BinderAdd | UiTarget::CorkAdd => {
                let nid = if target == UiTarget::BinderAdd { NID_BINDER_ADD } else { NID_CORK_ADD };
                let sid = self.doc.add_scene();
                self.doc.sem_log.log_human(ts, nid, "scene.add", "Scene", &format!("id={sid}"));
            }
            UiTarget::BinderDup | UiTarget::CorkDup => {
                let nid = if target == UiTarget::BinderDup { NID_BINDER_DUP } else { NID_CORK_DUP };
                self.doc.duplicate_active_scene();
                self.doc.sem_log.log_human(ts, nid, "scene.dup", "Scene", &format!("id={}", self.doc.active_scene_id));
            }
            UiTarget::BinderUp | UiTarget::CorkUp => {
                let nid = if target == UiTarget::BinderUp { NID_BINDER_UP } else { NID_CORK_UP };
                self.doc.move_active_scene_up();
                self.doc.sem_log.log_human(ts, nid, "scene.move", "Scene", "up");
            }
            UiTarget::BinderDn | UiTarget::CorkDn => {
                let nid = if target == UiTarget::BinderDn { NID_BINDER_DN } else { NID_CORK_DN };
                self.doc.move_active_scene_down();
                self.doc.sem_log.log_human(ts, nid, "scene.move", "Scene", "down");
            }
            UiTarget::BinderDel | UiTarget::CorkDel => {
                let nid = if target == UiTarget::BinderDel { NID_BINDER_DEL } else { NID_CORK_DEL };
                self.doc.delete_active_scene();
                self.doc.sem_log.log_human(ts, nid, "scene.delete", "Scene", &format!("count={}", self.doc.scenes.len()));
            }
            UiTarget::BinderStatus | UiTarget::EditorStatus | UiTarget::CorkStatus => {
                let nid = match target {
                    UiTarget::BinderStatus => NID_BINDER_STATUS,
                    UiTarget::EditorStatus => NID_EDITOR_STATUS,
                    _ => NID_CORK_STATUS,
                };
                if let Some(st) = self.doc.cycle_active_scene_status() {
                    self.doc.sem_log.log_human(ts, nid, "scene.status", "Scene", st.label());
                }
            }
            UiTarget::BinderScrollUp => {
                self.doc.scroll_binder(-1);
                let off = self.doc.binder_scroll;
                self.doc.sem_log.log_human(ts, NID_BINDER_SCROLL_UP, "scroll", "Binder", &format!("offset={off}"));
            }
            UiTarget::BinderScrollDn => {
                self.doc.scroll_binder(1);
                let off = self.doc.binder_scroll;
                self.doc.sem_log.log_human(ts, NID_BINDER_SCROLL_DN, "scroll", "Binder", &format!("offset={off}"));
            }

            UiTarget::EditorPrevScene => {
                self.doc.select_prev_scene();
                self.doc.sem_log.log_human(ts, NID_EDITOR_PREV, "scene.select", "Previous Scene", &format!("id={}", self.doc.active_scene_id));
            }
            UiTarget::EditorNextScene => {
                self.doc.select_next_scene();
                self.doc.sem_log.log_human(ts, NID_EDITOR_NEXT, "scene.select", "Next Scene", &format!("id={}", self.doc.active_scene_id));
            }
            UiTarget::EditorBreak => {
                self.doc.insert_scene_break();
                self.doc.sem_log.log_human(ts, NID_EDITOR_BREAK, "scene.break", "Manuscript", "***");
            }
            UiTarget::EditorFont => {
                self.doc.toggle_editor_font_size();
                let px = self.doc.editor_font_px;
                self.doc.sem_log.log_human(ts, NID_EDITOR_FONT, "font", "Editor Font", &format!("{px}px"));
            }
            UiTarget::EditorScrollUp => {
                self.doc.scroll_editor(-4);
                let ln = self.doc.editor_scroll_lines;
                self.doc.sem_log.log_human(ts, NID_EDITOR_SCROLL_UP, "scroll", "Manuscript", &format!("line={ln}"));
            }
            UiTarget::EditorScrollDn => {
                self.doc.scroll_editor(4);
                let ln = self.doc.editor_scroll_lines;
                self.doc.sem_log.log_human(ts, NID_EDITOR_SCROLL_DN, "scroll", "Manuscript", &format!("line={ln}"));
            }

            UiTarget::InspChPrev => {
                self.doc.change_active_scene_chapter(-1);
                self.doc.sem_log.log_human(ts, NID_INSP_CH_PREV, "chapter.set", "Chapter", "prev");
            }
            UiTarget::InspChNext => {
                self.doc.change_active_scene_chapter(1);
                self.doc.sem_log.log_human(ts, NID_INSP_CH_NEXT, "chapter.set", "Chapter", "next");
            }
            UiTarget::InspSnapRestore => {
                self.doc.restore_latest_snapshot();
                let st = self.doc.status.clone();
                self.doc.sem_log.log_human(ts, NID_INSP_SNAP_RESTORE, "snapshot.restore", "Scene Snapshot", &st);
            }
            UiTarget::InspGoalSlider => {
                self.doc.inc_daily_goal();
                let g = self.doc.daily_goal;
                self.doc.sem_log.log_human(ts, NID_INSP_GOAL_SLIDER, "goal", "Daily Goal", &format!("{g}"));
            }
            UiTarget::InspGoalDec => {
                self.doc.dec_daily_goal();
                let g = self.doc.daily_goal;
                self.doc.sem_log.log_human(ts, NID_INSP_GOAL_DEC, "goal", "Daily Goal", &format!("{g}"));
            }
            UiTarget::InspGoalInc => {
                self.doc.inc_daily_goal();
                let g = self.doc.daily_goal;
                self.doc.sem_log.log_human(ts, NID_INSP_GOAL_INC, "goal", "Daily Goal", &format!("{g}"));
            }

            UiTarget::CorkOpen => {
                let sid = self.doc.active_scene_id;
                self.doc.open_scene_in_editor(sid);
                self.doc.sem_log.log_human(ts, NID_CORK_OPEN, "scene.open", "Corkboard", &format!("id={sid}"));
            }
            UiTarget::CorkPrevPage => {
                self.doc.change_corkboard_page(-1);
                let pg = self.doc.corkboard_page + 1;
                self.doc.sem_log.log_human(ts, NID_CORK_PREV_PAGE, "scroll", "Corkboard", &format!("page={pg}"));
            }
            UiTarget::CorkNextPage => {
                self.doc.change_corkboard_page(1);
                let pg = self.doc.corkboard_page + 1;
                self.doc.sem_log.log_human(ts, NID_CORK_NEXT_PAGE, "scroll", "Corkboard", &format!("page={pg}"));
            }
            UiTarget::CorkCardStatus(slot) => {
                let (start, end) = self.doc.visible_corkboard_range();
                if start + slot < end {
                    let sid = self.doc.scenes[start + slot].id;
                    if let Some(st) = self.doc.cycle_scene_status(sid) {
                        self.doc.sem_log.log_human(ts, NID_CORK_STATUS_BASE + slot as u32, "scene.status", "Card", st.label());
                    }
                }
            }
            UiTarget::CorkCard(slot) => {
                let (start, end) = self.doc.visible_corkboard_range();
                if start + slot < end {
                    let sid = self.doc.scenes[start + slot].id;
                    if self.doc.active_scene_id == sid {
                        self.doc.open_scene_in_editor(sid);
                        self.doc.sem_log.log_human(ts, NID_CORK_CARD_BASE + slot as u32, "scene.open", "Card", &format!("id={sid}"));
                    } else {
                        self.doc.select_scene(sid);
                        self.doc.sem_log.log_human(ts, NID_CORK_CARD_BASE + slot as u32, "select", "Card", &format!("id={sid}"));
                    }
                }
            }

            UiTarget::BibleRow(slot) => {
                let (start, end) = self.doc.visible_bible_range();
                if start + slot < end {
                    let cid = self.doc.cards[start + slot].id;
                    self.doc.select_card(cid);
                    self.doc.sem_log.log_human(ts, NID_BIBLE_ROW_BASE + slot as u32, "select", "Bible Card", &format!("id={cid}"));
                }
            }
            UiTarget::BibleAddChar => {
                let cid = self.doc.add_bible_card(BibleKind::Character);
                self.doc.focus = FocusField::BibleName;
                self.doc.sem_log.log_human(ts, NID_BIBLE_ADD_CHAR, "bible.add", "Character", &format!("id={cid}"));
            }
            UiTarget::BibleAddWorld => {
                let cid = self.doc.add_bible_card(BibleKind::World);
                self.doc.focus = FocusField::BibleName;
                self.doc.sem_log.log_human(ts, NID_BIBLE_ADD_WORLD, "bible.add", "World", &format!("id={cid}"));
            }
            UiTarget::BibleDup => {
                self.doc.duplicate_active_card();
                self.doc.sem_log.log_human(ts, NID_BIBLE_DUP, "bible.dup", "Bible Card", &format!("id={}", self.doc.active_card_id));
            }
            UiTarget::BibleUp => {
                self.doc.move_active_card_up();
                self.doc.sem_log.log_human(ts, NID_BIBLE_UP, "bible.move", "Bible Card", "up");
            }
            UiTarget::BibleDn => {
                self.doc.move_active_card_down();
                self.doc.sem_log.log_human(ts, NID_BIBLE_DN, "bible.move", "Bible Card", "down");
            }
            UiTarget::BibleDel => {
                self.doc.delete_active_card();
                self.doc.sem_log.log_human(ts, NID_BIBLE_DEL, "bible.delete", "Bible Card", &format!("count={}", self.doc.cards.len()));
            }
            UiTarget::BibleToggleKind => {
                if let Some(k) = self.doc.toggle_active_card_kind() {
                    self.doc.sem_log.log_human(ts, NID_BIBLE_TOGGLE_KIND, "bible.kind", "Bible Card", k.label());
                }
            }
            UiTarget::BibleMentionChip(slot) => {
                if let Some(card) = self.doc.active_card() {
                    let hits = scenes_mentioning_card(&self.doc.scenes, card);
                    if let Some(&sc_idx) = hits.get(slot) {
                        if let Some(sid) = self.doc.scenes.get(sc_idx).map(|s| s.id) {
                            self.doc.open_scene_in_editor(sid);
                            self.doc.sem_log.log_human(ts, NID_BIBLE_MENTION_BASE + slot as u32, "jump.mention", "Scene", &format!("id={sid}"));
                        }
                    }
                }
            }

            UiTarget::EditorTitle
            | UiTarget::EditorBody
            | UiTarget::InspSynopsis
            | UiTarget::InspNotes
            | UiTarget::BibleName
            | UiTarget::BibleRole
            | UiTarget::BibleTraits
            | UiTarget::BibleNotes => {}
        }
    }

    fn active_field_mut(&mut self, field: FocusField) -> Option<(&mut String, usize)> {
        match field {
            FocusField::SceneTitle => self.doc.active_scene_mut().map(|s| (&mut s.title, 120)),
            FocusField::SceneBody => self.doc.active_scene_mut().map(|s| (&mut s.body, 32_768)),
            FocusField::Synopsis => self.doc.active_scene_mut().map(|s| (&mut s.synopsis, 320)),
            FocusField::AuthorNotes => self.doc.active_scene_mut().map(|s| (&mut s.notes, 320)),
            FocusField::BibleName => self.doc.active_card_mut().map(|c| (&mut c.name, 96)),
            FocusField::BibleRole => self.doc.active_card_mut().map(|c| (&mut c.role, 96)),
            FocusField::BibleTraits => self.doc.active_card_mut().map(|c| (&mut c.traits, 160)),
            FocusField::BibleNotes => self.doc.active_card_mut().map(|c| (&mut c.notes, 2048)),
            FocusField::None => None,
        }
    }

    fn apply_text_key(
        &mut self,
        field: FocusField,
        vk: u16,
        mods: u32,
        input: u32,
        is_backspace: bool,
    ) -> bool {
        let before_if_armed = if self.edit_undo_armed {
            self.active_field_mut(field).map(|(s, _)| s.clone())
        } else {
            None
        };

        let mut ime = core::mem::take(&mut self.ime);
        let changed = if let Some((target, max_bytes)) = self.active_field_mut(field) {
            ime.sync(target, input);
            if is_backspace {
                ime.backspace(target);
                true
            } else {
                ime.key(target, vk, mods, max_bytes).is_some()
            }
        } else {
            false
        };
        self.ime = ime;

        if changed {
            if let Some(before) = before_if_armed {
                if let Some((target, _)) = self.active_field_mut(field) {
                    let after = core::mem::replace(target, before);
                    self.doc.push_undo();
                    if let Some((target2, _)) = self.active_field_mut(field) {
                        *target2 = after;
                    }
                }
                self.edit_undo_armed = false;
            }
            self.doc.dirty = true;
            let (nid, lbl) = Self::focus_node_id(field);
            self.doc.sem_log.log_human(
                now_ms(),
                nid,
                if is_backspace { "text.backspace" } else { "text.edit" },
                lbl,
                "typed",
            );
        }
        changed
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let ts = now_ms();

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        self.flush_ime();
                        let ok = self.doc.undo();
                        self.doc.sem_log.log_human(ts, NID_UNDO, "shortcut.undo", "Ctrl+Z", if ok { "ok" } else { "empty" });
                        return ok;
                    }
                    b'y' => {
                        self.flush_ime();
                        let ok = self.doc.redo();
                        self.doc.sem_log.log_human(ts, NID_REDO, "shortcut.redo", "Ctrl+Y", if ok { "ok" } else { "empty" });
                        return ok;
                    }
                    b's' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.save_project_to_fs(&mut self.fs) {
                            self.doc.status = format!("Save failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_SAVE, "shortcut.save", "Ctrl+S", "ok");
                        }
                        return true;
                    }
                    b'e' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.export_epub_to_fs(&mut self.fs) {
                            self.doc.status = format!("EPUB export failed: {e}");
                        } else {
                            self.doc.sem_log.log_human(ts, NID_EXPORT_EPUB, "shortcut.export", "Ctrl+E", "epub");
                        }
                        return true;
                    }
                    b'n' => {
                        self.flush_ime();
                        let sid = self.doc.add_scene();
                        self.doc.sem_log.log_human(ts, NID_BINDER_ADD, "shortcut.new", "Ctrl+N", &format!("id={sid}"));
                        return true;
                    }
                    b'd' => {
                        self.flush_ime();
                        self.doc.duplicate_active_scene();
                        self.doc.sem_log.log_human(ts, NID_BINDER_DUP, "shortcut.dup", "Ctrl+D", &format!("id={}", self.doc.active_scene_id));
                        return true;
                    }
                    b'f' => {
                        self.flush_ime();
                        self.doc.toggle_focus_mode();
                        let st = if self.doc.focus_mode { "on" } else { "off" };
                        self.doc.sem_log.log_human(ts, NID_FOCUS_MODE, "shortcut.focus", "Ctrl+F", st);
                        return true;
                    }
                    b'1' => {
                        self.flush_ime();
                        self.doc.set_mode(ViewMode::Editor);
                        self.doc.sem_log.log_human(ts, NID_MODE_BASE, "shortcut.mode", "Ctrl+1", "Editor");
                        return true;
                    }
                    b'2' => {
                        self.flush_ime();
                        self.doc.set_mode(ViewMode::Corkboard);
                        self.doc.sem_log.log_human(ts, NID_MODE_BASE + 1, "shortcut.mode", "Ctrl+2", "Corkboard");
                        return true;
                    }
                    b'3' => {
                        self.flush_ime();
                        self.doc.set_mode(ViewMode::StoryBible);
                        self.doc.sem_log.log_human(ts, NID_MODE_BASE + 2, "shortcut.mode", "Ctrl+3", "Story Bible");
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        if vk == VK_TAB {
            let next = match (self.doc.mode, self.doc.focus) {
                (ViewMode::Editor, FocusField::SceneTitle) => FocusField::SceneBody,
                (ViewMode::Editor, FocusField::SceneBody) if !self.doc.focus_mode => FocusField::Synopsis,
                (ViewMode::Editor, FocusField::Synopsis) => FocusField::AuthorNotes,
                (ViewMode::Editor, FocusField::AuthorNotes) => FocusField::SceneTitle,
                (ViewMode::Editor, _) => FocusField::SceneBody,
                (ViewMode::StoryBible, FocusField::BibleName) => FocusField::BibleRole,
                (ViewMode::StoryBible, FocusField::BibleRole) => FocusField::BibleTraits,
                (ViewMode::StoryBible, FocusField::BibleTraits) => FocusField::BibleNotes,
                (ViewMode::StoryBible, FocusField::BibleNotes) => FocusField::BibleName,
                (ViewMode::StoryBible, _) => FocusField::BibleName,
                (ViewMode::Corkboard, _) => FocusField::None,
            };
            self.set_focus(next);
            return true;
        }

        if self.doc.focus != FocusField::None {
            match vk {
                VK_ESCAPE => {
                    self.set_focus(FocusField::None);
                    return true;
                }
                VK_RETURN => {
                    if matches!(self.doc.focus, FocusField::SceneBody | FocusField::BibleNotes) {
                        self.flush_ime();
                        if self.edit_undo_armed {
                            self.doc.push_undo();
                            self.edit_undo_armed = false;
                        }
                        if let Some((target, max_bytes)) = self.active_field_mut(self.doc.focus) {
                            if target.len() + 1 <= max_bytes {
                                target.push('\n');
                                self.doc.dirty = true;
                            }
                        }
                        return true;
                    }
                    self.set_focus(FocusField::None);
                    return true;
                }
                VK_BACK => {
                    return self.apply_text_key(self.doc.focus, vk, mods, input, true);
                }
                VK_UP if self.doc.focus == FocusField::SceneBody => {
                    self.doc.scroll_editor(-2);
                    return true;
                }
                VK_DOWN if self.doc.focus == FocusField::SceneBody => {
                    self.doc.scroll_editor(2);
                    return true;
                }
                _ => {
                    return self.apply_text_key(self.doc.focus, vk, mods, input, false);
                }
            }
        }

        // Unfocused navigation keys
        match vk {
            VK_UP => self.doc.select_prev_scene(),
            VK_DOWN => self.doc.select_next_scene(),
            _ => false,
        }
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, &self.doc) {
            Some(
                UiTarget::EditorTitle
                | UiTarget::EditorBody
                | UiTarget::InspSynopsis
                | UiTarget::InspNotes
                | UiTarget::BibleName
                | UiTarget::BibleRole
                | UiTarget::BibleTraits
                | UiTarget::BibleNotes,
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Drawing Helpers
    // ========================================================================

    fn draw_pill_btn(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        rect: Rect,
        label: &str,
        active: bool,
        primary: bool,
        danger: bool,
        hovered: bool,
        enabled: bool,
    ) {
        let bg = if !enabled {
            c(p.inset)
        } else if primary {
            if hovered { WARM_GOLD_SOFT } else { WARM_GOLD }
        } else if active {
            mix_rgb(c(p.raised), WARM_GOLD, 64)
        } else if danger && hovered {
            mix_rgb(c(p.raised), ROSE, 95)
        } else if hovered {
            mix_rgb(c(p.raised), c(p.text), 28)
        } else {
            c(p.raised)
        };
        let border = if !enabled {
            c(p.line)
        } else if primary || active {
            WARM_GOLD
        } else if danger && hovered {
            ROSE
        } else if hovered {
            mix_rgb(c(p.line), WARM_GOLD_SOFT, 140)
        } else {
            c(p.line)
        };
        let ink = if !enabled {
            c(p.muted)
        } else if primary {
            Color::rgb(20, 16, 12)
        } else if active {
            WARM_GOLD_SOFT
        } else {
            c(p.text)
        };

        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);

        let weight = if primary || active { Weight::Bold } else { Weight::Regular };
        let fitted = fit_text_ellipsis(weight, 12, label, rect.width() - 8);
        let tw = fonts::text_width(weight, 12, &fitted);
        let tx = rect.left + ((rect.width() - tw) / 2).max(4);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, weight, 12, tx, ty, &fitted, ink, rect);
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        for (i, vm) in ViewMode::ALL.iter().copied().enumerate() {
            let t = UiTarget::ModeTab(i);
            self.draw_pill_btn(
                surf,
                p,
                layout::mode_tab_rect(i),
                vm.label(),
                self.doc.mode == vm,
                false,
                false,
                self.hover == Some(t),
                true,
            );
        }

        // Subtle dividers
        surf.fill_rect(Rect::from_xywh(260, 41, 1, 18), c(p.line));
        surf.fill_rect(Rect::from_xywh(542, 41, 1, 18), c(p.line));

        self.draw_pill_btn(
            surf,
            p,
            layout::focus_btn_rect(),
            "Focus",
            self.doc.focus_mode,
            false,
            false,
            self.hover == Some(UiTarget::ToggleFocus),
            true,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::theme_btn_rect(),
            self.doc.editor_theme.button_label(),
            self.doc.editor_theme == EditorTheme::WarmPaper,
            false,
            false,
            self.hover == Some(UiTarget::ToggleTheme),
            true,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::undo_btn_rect(),
            "Undo",
            false,
            false,
            false,
            self.hover == Some(UiTarget::Undo),
            self.doc.can_undo(),
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::redo_btn_rect(),
            "Redo",
            false,
            false,
            false,
            self.hover == Some(UiTarget::Redo),
            self.doc.can_redo(),
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::snap_btn_rect(),
            "Snap",
            false,
            false,
            false,
            self.hover == Some(UiTarget::Snapshot),
            true,
        );

        self.draw_pill_btn(
            surf,
            p,
            layout::save_btn_rect(),
            "Save",
            false,
            false,
            false,
            self.hover == Some(UiTarget::SaveJson),
            true,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::load_btn_rect(),
            "Load",
            false,
            false,
            false,
            self.hover == Some(UiTarget::LoadJson),
            true,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::epub_btn_rect(),
            "EPUB 3",
            false,
            true,
            false,
            self.hover == Some(UiTarget::ExportEpub),
            true,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::md_btn_rect(),
            "MD",
            false,
            false,
            false,
            self.hover == Some(UiTarget::ExportMd),
            true,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::pdf_btn_rect(),
            "PDF",
            false,
            false,
            false,
            self.hover == Some(UiTarget::ExportPdf),
            true,
        );
        self.draw_pill_btn(
            surf,
            p,
            layout::demo_btn_rect(),
            "Demo",
            false,
            false,
            false,
            self.hover == Some(UiTarget::ReloadDemo),
            true,
        );
    }

    fn draw_binder(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette, m: &NovelMetrics) {
        surf.fill_rect(BINDER_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(BINDER_RECT.right - 1, BINDER_RECT.top, BINDER_RECT.right, BINDER_RECT.bottom),
            c(p.line),
        );

        // Binder header
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            10,
            74,
            "BINDER",
            WARM_GOLD_SOFT,
            BINDER_RECT,
        );
        let cnt_str = format!("{} Ch · {} Scn", m.chapter_count, m.scene_count);
        let cw = fonts::text_width(Weight::Regular, 12, &cnt_str);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            (BINDER_RECT.right - cw - 10).max(66),
            74,
            &cnt_str,
            c(p.muted),
            BINDER_RECT,
        );

        // Book Title mini card
        let bc = layout::binder_book_card_rect();
        surf.fill_rounded_rect(bc, 6, mix_rgb(c(p.inset), WARM_GOLD, 22));
        surf.draw_rounded_outline(bc, 6, mix_rgb(c(p.line), WARM_GOLD, 95));
        let btitle = fit_text_ellipsis(Weight::Bold, 12, &self.doc.title, bc.width() - 14);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, bc.left + 7, bc.top + 3, &btitle, c(p.text), bc);
        let bsub = fit_text_ellipsis(Weight::Regular, 12, &self.doc.author, bc.width() - 14);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, bc.left + 7, bc.top + 19, &bsub, c(p.muted), bc);

        // Scene rows
        let (b_start, b_end) = self.doc.visible_binder_range();
        for (slot, sc) in self.doc.scenes[b_start..b_end].iter().enumerate() {
            let r = layout::binder_scene_rect(slot);
            let selected = sc.id == self.doc.active_scene_id;
            let hovered = self.hover == Some(UiTarget::BinderScene(slot));
            let bg = if selected {
                mix_rgb(c(p.raised), WARM_GOLD, 42)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.inset)
            };
            let border = if selected {
                WARM_GOLD
            } else if hovered {
                mix_rgb(c(p.line), WARM_GOLD_SOFT, 110)
            } else {
                c(p.line)
            };
            surf.fill_rounded_rect(r, 5, bg);
            surf.draw_rounded_outline(r, 5, border);

            let (sr, sg, sb) = sc.status.rgb();
            let dot_col = Color::rgb(sr, sg, sb);
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 5, r.top + 7, 4, r.height() - 14), 2, dot_col);

            let title_clip = Rect::from_xywh(r.left + 14, r.top + 2, r.width() - 20, 17);
            let t_fit = fit_text_ellipsis(Weight::Bold, 12, &sc.title, title_clip.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                title_clip.left,
                r.top + 3,
                &t_fit,
                if selected { WARM_GOLD_SOFT } else { c(p.text) },
                title_clip,
            );

            let sm = TextMetrics::from_text(&sc.body);
            let sub = format!("Ch.{} · {}자 · {}", sc.chapter, sm.chars_with_spaces, sc.status.label());
            let sub_clip = Rect::from_xywh(r.left + 14, r.top + 19, r.width() - 20, 16);
            let s_fit = fit_text_ellipsis(Weight::Regular, 12, &sub, sub_clip.width());
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                sub_clip.left,
                r.top + 19,
                &s_fit,
                c(p.muted),
                sub_clip,
            );
        }

        // Binder CRUD buttons
        let has_prev = self.doc.active_scene_index().unwrap_or(0) > 0;
        let has_next = self
            .doc
            .active_scene_index()
            .map(|i| i + 1 < self.doc.scenes.len())
            .unwrap_or(false);
        self.draw_pill_btn(surf, p, layout::binder_add_rect(), "+Scene", false, false, false, self.hover == Some(UiTarget::BinderAdd), true);
        self.draw_pill_btn(surf, p, layout::binder_dup_rect(), "Dup", false, false, false, self.hover == Some(UiTarget::BinderDup), true);
        self.draw_pill_btn(surf, p, layout::binder_up_rect(), "Up", false, false, false, self.hover == Some(UiTarget::BinderUp), has_prev);
        self.draw_pill_btn(surf, p, layout::binder_dn_rect(), "Dn", false, false, false, self.hover == Some(UiTarget::BinderDn), has_next);

        self.draw_pill_btn(surf, p, layout::binder_del_rect(), "Del", false, false, true, self.hover == Some(UiTarget::BinderDel), self.doc.scenes.len() > 1);
        self.draw_pill_btn(surf, p, layout::binder_status_rect(), "Status", false, false, false, self.hover == Some(UiTarget::BinderStatus), true);
        self.draw_pill_btn(surf, p, layout::binder_scroll_up_rect(), "^", false, false, false, self.hover == Some(UiTarget::BinderScrollUp), self.doc.binder_scroll > 0);
        self.draw_pill_btn(surf, p, layout::binder_scroll_dn_rect(), "v", false, false, false, self.hover == Some(UiTarget::BinderScrollDn), b_end < self.doc.scenes.len());
    }

    fn draw_editor_sheet(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette, m: &NovelMetrics) {
        let fm = self.doc.focus_mode;
        let surround = if fm { WORKSPACE_RECT } else { EDITOR_PANEL_RECT };
        let desk_bg = mix_rgb(c(p.inset), Color::rgb(12, 10, 9), 90);
        surf.fill_rect(surround, desk_bg);

        let sheet = layout::editor_sheet_rect(fm);
        let (sheet_bg, sheet_border, ink, ink_muted, field_bg) = match self.doc.editor_theme {
            EditorTheme::DarkGlass => (
                mix_rgb(c(p.surface), Color::rgb(26, 22, 18), 70),
                mix_rgb(c(p.line), WARM_GOLD, 65),
                Color::rgb(242, 238, 230),
                c(p.muted),
                mix_rgb(c(p.inset), Color::rgb(20, 17, 14), 80),
            ),
            EditorTheme::WarmPaper => (
                Color::rgb(251, 247, 239),
                Color::rgb(214, 200, 178),
                Color::rgb(32, 28, 24),
                Color::rgb(115, 102, 86),
                Color::rgb(244, 238, 226),
            ),
        };

        // Subtle warm paper drop shadow + rounded sheet card
        surf.fill_rounded_rect(
            Rect::from_xywh(sheet.left + 2, sheet.top + 2, sheet.width(), sheet.height()),
            8,
            Color::rgb(8, 10, 16),
        );
        surf.fill_rounded_rect(sheet, 8, sheet_bg);
        surf.draw_rounded_outline(sheet, 8, sheet_border);

        // Editable Scene Title box
        let tr = layout::editor_title_rect(fm);
        let title_focused = self.doc.focus == FocusField::SceneTitle;
        surf.fill_rounded_rect(tr, 5, field_bg);
        surf.draw_rounded_outline(tr, 5, if title_focused { WARM_GOLD } else { sheet_border });
        let raw_title = self.doc.active_scene().map(|s| s.title.as_str()).unwrap_or("");
        let shown_title = if title_focused {
            self.ime.shown(raw_title)
        } else {
            String::from(raw_title)
        };
        let t_draw = if title_focused {
            fit_text_tail(Weight::Bold, 14, &shown_title, tr.width() - 16)
        } else {
            fit_text_ellipsis(Weight::Bold, 14, &shown_title, tr.width() - 16)
        };
        let t_clip = Rect::from_xywh(tr.left + 8, tr.top + 4, tr.width() - 14, tr.height() - 6);
        fonts::draw_text(surf, &self.font, Weight::Bold, 14, t_clip.left, tr.top + 6, &t_draw, ink, t_clip);
        if title_focused {
            let cx = t_clip.left + fonts::text_width(Weight::Bold, 14, &t_draw) + 1;
            if cx < tr.right - 4 {
                surf.fill_rect(Rect::from_xywh(cx, tr.top + 6, 2, 16), WARM_GOLD);
            }
        }

        // Scene Status Pill button
        let sr = layout::editor_status_rect(fm);
        let status = self.doc.active_scene().map(|s| s.status).unwrap_or(crate::model::SceneStatus::Draft);
        let (cr, cg, cb) = status.rgb();
        let st_col = Color::rgb(cr, cg, cb);
        let st_bg = mix_rgb(sheet_bg, st_col, 48);
        surf.fill_rounded_rect(sr, 5, st_bg);
        surf.draw_rounded_outline(
            sr,
            5,
            if self.hover == Some(UiTarget::EditorStatus) { WARM_GOLD_SOFT } else { st_col },
        );
        let st_lbl = status.label();
        let st_w = fonts::text_width(Weight::Bold, 12, st_lbl);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            sr.left + (sr.width() - st_w) / 2,
            sr.top + (sr.height() - FONT_H) / 2,
            st_lbl,
            if self.doc.editor_theme == EditorTheme::WarmPaper { Color::rgb(40, 32, 24) } else { st_col },
            sr,
        );

        // Literary header rule
        surf.fill_rect(Rect::from_xywh(sheet.left + 14, sheet.top + 44, sheet.width() - 28, 1), sheet_border);

        // Wrapped Manuscript Body Editor
        let br = layout::editor_body_rect(fm);
        let body_focused = self.doc.focus == FocusField::SceneBody;
        if body_focused {
            surf.draw_rounded_outline(
                Rect::from_xywh(br.left - 3, br.top - 2, br.width() + 6, br.height() + 4),
                5,
                mix_rgb(sheet_border, WARM_GOLD, 160),
            );
        }

        let raw_body = self.doc.active_scene().map(|s| s.body.as_str()).unwrap_or("");
        let shown_body = if body_focused {
            self.ime.shown(raw_body)
        } else {
            String::from(raw_body)
        };
        let px = self.doc.editor_font_px;
        let line_h: i32 = if px >= 16 { 24 } else { 21 };
        let inner_w = br.width() - 12;
        let lines = wrap_multiline_measured(Weight::Regular, px, &shown_body, inner_w);
        let max_vis = ((br.height() - 8) / line_h).max(1) as usize;
        let max_scroll = lines.len().saturating_sub(max_vis);
        let scroll = self.doc.editor_scroll_lines.min(max_scroll);

        for (vi, line) in lines.iter().skip(scroll).take(max_vis).enumerate() {
            let ly = br.top + 4 + (vi as i32) * line_h;
            if line.trim() == "***" {
                let mw = fonts::text_width(Weight::Bold, px, "*  *  *");
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    px,
                    br.left + (br.width() - mw) / 2,
                    ly,
                    "*  *  *",
                    WARM_GOLD,
                    br,
                );
            } else {
                fonts::draw_text(surf, &self.font, Weight::Regular, px, br.left + 4, ly, line, ink, br);
            }
        }

        // Caret at end of manuscript when focused & visible
        if body_focused && !lines.is_empty() {
            let last_idx = lines.len() - 1;
            if last_idx >= scroll && last_idx < scroll + max_vis {
                let vi = last_idx - scroll;
                let ly = br.top + 4 + (vi as i32) * line_h;
                let lw = fonts::text_width(Weight::Regular, px, &lines[last_idx]);
                let cx = (br.left + 4 + lw + 1).min(br.right - 4);
                surf.fill_rect(Rect::from_xywh(cx, ly + 1, 2, (px as i32) + 2), WARM_GOLD);
            }
        }

        // Subtle scrollbar indicator on right edge of body
        if lines.len() > max_vis {
            let track = Rect::from_xywh(br.right - 4, br.top + 4, 3, br.height() - 8);
            surf.fill_rounded_rect(track, 1, sheet_border);
            let thumb_h = ((track.height() * max_vis as i32) / lines.len() as i32).max(18);
            let thumb_y = track.top
                + ((track.height() - thumb_h) * scroll as i32) / max_scroll.max(1) as i32;
            surf.fill_rounded_rect(Rect::from_xywh(track.left, thumb_y, 3, thumb_h), 1, WARM_GOLD);
        }

        // Bottom Sheet Footer rule & controls
        surf.fill_rect(Rect::from_xywh(sheet.left + 14, sheet.bottom - 40, sheet.width() - 28, 1), sheet_border);

        let has_prev = self.doc.active_scene_index().unwrap_or(0) > 0;
        let has_next = self
            .doc
            .active_scene_index()
            .map(|i| i + 1 < self.doc.scenes.len())
            .unwrap_or(false);
        self.draw_pill_btn(surf, p, layout::editor_prev_scene_rect(fm), "Prev", false, false, false, self.hover == Some(UiTarget::EditorPrevScene), has_prev);
        self.draw_pill_btn(surf, p, layout::editor_next_scene_rect(fm), "Next", false, false, false, self.hover == Some(UiTarget::EditorNextScene), has_next);
        self.draw_pill_btn(surf, p, layout::editor_break_rect(fm), "+ ***", false, false, false, self.hover == Some(UiTarget::EditorBreak), true);
        let f_lbl = format!("{}px", self.doc.editor_font_px);
        self.draw_pill_btn(surf, p, layout::editor_font_rect(fm), &f_lbl, false, false, false, self.hover == Some(UiTarget::EditorFont), true);

        // Middle compact scene stats readout between font btn and scroll btns
        let mid_left = layout::editor_font_rect(fm).right + 6;
        let mid_right = layout::editor_scroll_up_rect(fm).left - 6;
        if mid_right > mid_left + 20 {
            let mid_rect = Rect::from_xywh(mid_left, sheet.bottom - 34, mid_right - mid_left, 26);
            let sc_stat = if fm {
                format!(
                    "Scene: {}자 (제외 {}) · 원고지 {} · {}w · ~{}m",
                    format_commas(m.active.chars_with_spaces),
                    format_commas(m.active.chars_no_spaces),
                    m.active.format_wongoji(),
                    m.active.words,
                    m.active.reading_minutes
                )
            } else {
                format!("{}자 · {}", m.active.chars_with_spaces, m.active.format_wongoji())
            };
            let fit = fit_text_ellipsis(Weight::Regular, 12, &sc_stat, mid_rect.width());
            let fw = fonts::text_width(Weight::Regular, 12, &fit);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                mid_rect.left + (mid_rect.width() - fw) / 2,
                mid_rect.top + 5,
                &fit,
                ink_muted,
                mid_rect,
            );
        }

        self.draw_pill_btn(surf, p, layout::editor_scroll_up_rect(fm), "Sc^", false, false, false, self.hover == Some(UiTarget::EditorScrollUp), scroll > 0);
        self.draw_pill_btn(surf, p, layout::editor_scroll_dn_rect(fm), "Scv", false, false, false, self.hover == Some(UiTarget::EditorScrollDn), scroll < max_scroll);
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette, m: &NovelMetrics) {
        surf.fill_rect(INSPECTOR_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(INSPECTOR_RECT.left, INSPECTOR_RECT.top, INSPECTOR_RECT.left + 1, INSPECTOR_RECT.bottom),
            c(p.line),
        );

        // Synopsis
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 668, 74, "SYNOPSIS", WARM_GOLD_SOFT, INSPECTOR_RECT);
        let syn_r = layout::insp_synopsis_rect();
        let syn_foc = self.doc.focus == FocusField::Synopsis;
        surf.fill_rounded_rect(syn_r, 5, c(p.inset));
        surf.draw_rounded_outline(syn_r, 5, if syn_foc { WARM_GOLD } else { c(p.line) });
        let raw_syn = self.doc.active_scene().map(|s| s.synopsis.as_str()).unwrap_or("");
        let shown_syn = if syn_foc { self.ime.shown(raw_syn) } else { String::from(raw_syn) };
        for (li, line) in wrap_clamped(Weight::Regular, 12, &shown_syn, syn_r.width() - 12, 4).iter().enumerate() {
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, syn_r.left + 6, syn_r.top + 4 + (li as i32) * 15, line, c(p.text), syn_r);
        }

        // Author Notes
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 668, 166, "AUTHOR NOTES", WARM_GOLD_SOFT, INSPECTOR_RECT);
        let note_r = layout::insp_notes_rect();
        let note_foc = self.doc.focus == FocusField::AuthorNotes;
        surf.fill_rounded_rect(note_r, 5, c(p.inset));
        surf.draw_rounded_outline(note_r, 5, if note_foc { WARM_GOLD } else { c(p.line) });
        let raw_note = self.doc.active_scene().map(|s| s.notes.as_str()).unwrap_or("");
        let shown_note = if note_foc { self.ime.shown(raw_note) } else { String::from(raw_note) };
        for (li, line) in wrap_clamped(Weight::Regular, 12, &shown_note, note_r.width() - 12, 3).iter().enumerate() {
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, note_r.left + 6, note_r.top + 4 + (li as i32) * 16, line, c(p.muted), note_r);
        }

        // Chapter selector
        let ch_num = self.doc.active_scene().map(|s| s.chapter).unwrap_or(1);
        self.draw_pill_btn(surf, p, layout::insp_ch_prev_rect(), "Ch-", false, false, false, self.hover == Some(UiTarget::InspChPrev), ch_num > 1);
        let ch_box = Rect::from_xywh(712, 250, 112, 24);
        surf.fill_rounded_rect(ch_box, 5, c(p.inset));
        surf.draw_rounded_outline(ch_box, 5, c(p.line));
        let ch_txt = format!("Chapter {ch_num}");
        let chw = fonts::text_width(Weight::Bold, 12, &ch_txt);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, ch_box.left + (ch_box.width() - chw) / 2, ch_box.top + 4, &ch_txt, c(p.text), ch_box);
        self.draw_pill_btn(surf, p, layout::insp_ch_next_rect(), "Ch+", false, false, false, self.hover == Some(UiTarget::InspChNext), ch_num < 24);

        // Snapshot backup & restore
        let snap_cnt = self.doc.active_scene().map(|s| s.snapshots.len()).unwrap_or(0);
        let snap_lbl = format!("Snap ({snap_cnt})");
        self.draw_pill_btn(surf, p, layout::insp_snap_save_rect(), &snap_lbl, false, false, false, self.hover == Some(UiTarget::InspSnapSave), true);
        self.draw_pill_btn(surf, p, layout::insp_snap_restore_rect(), "Restore", false, false, false, self.hover == Some(UiTarget::InspSnapRestore), snap_cnt > 0);

        // Writer Metrics Card
        let mr = layout::insp_metrics_rect();
        surf.fill_rounded_rect(mr, 6, c(p.inset));
        surf.draw_rounded_outline(mr, 6, mix_rgb(c(p.line), WARM_GOLD, 65));
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, mr.left + 8, mr.top + 6, "WRITER METRICS", WARM_GOLD_SOFT, mr);

        let rows = [
            ("공백포함", format!("{}자", format_commas(m.total.chars_with_spaces)), c(p.text)),
            ("공백제외", format!("{}자", format_commas(m.total.chars_no_spaces)), c(p.text)),
            ("200자 원고지", format!("{} ({}장)", m.total.format_wongoji(), m.total.wongoji_sheets), WARM_GOLD_SOFT),
            ("Words / Read", format!("{} w · {} min", format_commas(m.total.words), m.total.reading_minutes), EMERALD),
            ("Active Scene", format!("{}자 ({})", format_commas(m.active.chars_with_spaces), m.active.format_wongoji()), c(p.muted)),
        ];
        for (ri, (k, v, val_col)) in rows.iter().enumerate() {
            let ry = mr.top + 25 + (ri as i32) * 20;
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, mr.left + 8, ry, k, c(p.muted), mr);
            let kw = fonts::text_width(Weight::Regular, 12, k);
            let min_vx = mr.left + 8 + kw + 6;
            let vw = fonts::text_width(Weight::Bold, 12, v);
            let vx = (mr.right - vw - 8).max(min_vx);
            let v_clip = Rect::from_xywh(vx, ry, (mr.right - vx - 6).max(8), 18);
            let v_fit = fit_text_ellipsis(Weight::Bold, 12, v, v_clip.width());
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, vx, ry, &v_fit, *val_col, v_clip);
        }

        // Daily Writing Goal Card
        let gr = layout::insp_goal_card_rect();
        surf.fill_rounded_rect(gr, 6, c(p.inset));
        surf.draw_rounded_outline(gr, 6, if m.goal_pct >= 100 { EMERALD } else { c(p.line) });
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, gr.left + 8, gr.top + 6, "DAILY GOAL", WARM_GOLD_SOFT, gr);
        let pct_str = format!("{}%", m.goal_pct);
        let pw = fonts::text_width(Weight::Bold, 12, &pct_str);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            gr.right - pw - 8,
            gr.top + 6,
            &pct_str,
            if m.goal_pct >= 100 { EMERALD } else { WARM_GOLD_SOFT },
            gr,
        );

        // Progress bar
        let bar = Rect::from_xywh(gr.left + 8, gr.top + 26, gr.width() - 16, 12);
        surf.fill_rounded_rect(bar, 4, c(p.raised));
        let fill_w = ((bar.width() as usize * m.goal_bar_pct) / 100) as i32;
        if fill_w > 0 {
            let f_col = if m.goal_pct >= 100 { EMERALD } else { WARM_GOLD };
            surf.fill_rounded_rect(Rect::from_xywh(bar.left, bar.top, fill_w.max(4), bar.height()), 4, f_col);
        }

        let prog_lbl = format!(
            "{} / {} chars",
            format_commas(m.total.chars_with_spaces),
            format_commas(m.daily_goal)
        );
        let pf = fit_text_ellipsis(Weight::Regular, 12, &prog_lbl, gr.width() - 16);
        fonts::draw_text(surf, &self.font, Weight::Regular, 12, gr.left + 8, gr.top + 42, &pf, c(p.muted), gr);

        self.draw_pill_btn(surf, p, layout::insp_goal_dec_rect(), "-500", false, false, false, self.hover == Some(UiTarget::InspGoalDec), true);
        self.draw_pill_btn(surf, p, layout::insp_goal_inc_rect(), "+500", false, false, false, self.hover == Some(UiTarget::InspGoalInc), true);
    }

    fn draw_corkboard(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let bg = mix_rgb(c(p.inset), Color::rgb(24, 20, 16), 80);
        surf.fill_rect(WORKSPACE_RECT, bg);

        // Header & action buttons
        let hdr = format!(
            "CORKBOARD  ·  Page {}/{}  ({} Scenes)",
            self.doc.corkboard_page + 1,
            self.doc.corkboard_total_pages(),
            self.doc.scenes.len()
        );
        fonts::draw_text(surf, &self.font, Weight::Bold, 14, 14, 80, &hdr, WARM_GOLD_SOFT, WORKSPACE_RECT);

        let has_prev = self.doc.active_scene_index().unwrap_or(0) > 0;
        let has_next = self
            .doc
            .active_scene_index()
            .map(|i| i + 1 < self.doc.scenes.len())
            .unwrap_or(false);
        self.draw_pill_btn(surf, p, layout::cork_add_rect(), "+Scene", false, false, false, self.hover == Some(UiTarget::CorkAdd), true);
        self.draw_pill_btn(surf, p, layout::cork_dup_rect(), "Dup", false, false, false, self.hover == Some(UiTarget::CorkDup), true);
        self.draw_pill_btn(surf, p, layout::cork_up_rect(), "Move Up", false, false, false, self.hover == Some(UiTarget::CorkUp), has_prev);
        self.draw_pill_btn(surf, p, layout::cork_dn_rect(), "Move Dn", false, false, false, self.hover == Some(UiTarget::CorkDn), has_next);
        self.draw_pill_btn(surf, p, layout::cork_status_rect(), "Status", false, false, false, self.hover == Some(UiTarget::CorkStatus), true);
        self.draw_pill_btn(surf, p, layout::cork_open_rect(), "Open", false, true, false, self.hover == Some(UiTarget::CorkOpen), true);
        self.draw_pill_btn(surf, p, layout::cork_del_rect(), "Del", false, false, true, self.hover == Some(UiTarget::CorkDel), self.doc.scenes.len() > 1);
        self.draw_pill_btn(surf, p, layout::cork_prev_page_rect(), "Prev", false, false, false, self.hover == Some(UiTarget::CorkPrevPage), self.doc.corkboard_page > 0);
        self.draw_pill_btn(
            surf,
            p,
            layout::cork_next_page_rect(),
            "Next",
            false,
            false,
            false,
            self.hover == Some(UiTarget::CorkNextPage),
            self.doc.corkboard_page + 1 < self.doc.corkboard_total_pages(),
        );

        // 2x3 Index Cards
        let (c_start, c_end) = self.doc.visible_corkboard_range();
        for (slot, sc) in self.doc.scenes[c_start..c_end].iter().enumerate() {
            let card = layout::cork_card_rect(slot);
            let selected = sc.id == self.doc.active_scene_id;
            let hovered = matches!(self.hover, Some(UiTarget::CorkCard(s)) | Some(UiTarget::CorkCardStatus(s)) if s == slot);
            let (sr, sg, sb) = sc.status.rgb();
            let accent = Color::rgb(sr, sg, sb);

            let card_bg = if selected {
                mix_rgb(c(p.surface), WARM_GOLD, 26)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let card_bd = if selected { WARM_GOLD } else if hovered { WARM_GOLD_SOFT } else { c(p.line) };

            surf.fill_rounded_rect(card, 8, card_bg);
            surf.draw_rounded_outline(card, 8, card_bd);

            // Top colored pin strip
            surf.fill_rounded_rect(Rect::from_xywh(card.left + 1, card.top + 1, card.width() - 2, 5), 3, accent);

            // Chapter tag & status pill
            let ch_tag = format!("Ch.{}", sc.chapter);
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, card.left + 12, card.top + 13, &ch_tag, WARM_GOLD_SOFT, card);

            let st_r = layout::cork_card_status_rect(slot);
            surf.fill_rounded_rect(st_r, 4, mix_rgb(card_bg, accent, 55));
            surf.draw_rounded_outline(
                st_r,
                4,
                if self.hover == Some(UiTarget::CorkCardStatus(slot)) { WARM_GOLD_SOFT } else { accent },
            );
            let sl = sc.status.label();
            let slw = fonts::text_width(Weight::Bold, 12, sl);
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, st_r.left + (st_r.width() - slw) / 2, st_r.top + 3, sl, accent, st_r);

            // Scene title
            let t_clip = Rect::from_xywh(card.left + 12, card.top + 38, card.width() - 24, 22);
            let t_fit = fit_text_ellipsis(Weight::Bold, 14, &sc.title, t_clip.width());
            fonts::draw_text(surf, &self.font, Weight::Bold, 14, t_clip.left, t_clip.top, &t_fit, c(p.text), t_clip);

            // Subtle rule
            surf.fill_rect(Rect::from_xywh(card.left + 12, card.top + 64, card.width() - 24, 1), c(p.line));

            // Wrapped Synopsis (4 lines)
            let syn_clip = Rect::from_xywh(card.left + 12, card.top + 72, card.width() - 24, 86);
            for (li, line) in wrap_clamped(Weight::Regular, 12, &sc.synopsis, syn_clip.width(), 4).iter().enumerate() {
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    syn_clip.left,
                    syn_clip.top + (li as i32) * 18,
                    line,
                    c(p.muted),
                    syn_clip,
                );
            }

            // Bottom metrics footer inside card
            let foot = Rect::from_xywh(card.left + 1, card.bottom - 30, card.width() - 2, 29);
            surf.fill_rounded_rect(foot, 6, c(p.inset));
            let sm = TextMetrics::from_text(&sc.body);
            let stat = format!("{}자 · 원고지 {} · {}w", sm.chars_with_spaces, sm.format_wongoji(), sm.words);
            let stat_fit = fit_text_ellipsis(Weight::Regular, 12, &stat, foot.width() - 78);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, foot.left + 10, foot.top + 6, &stat_fit, c(p.text), foot);

            let hint = if selected { "Click=Edit" } else { "Select" };
            let hw = fonts::text_width(Weight::Bold, 12, hint);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                foot.right - hw - 10,
                foot.top + 6,
                hint,
                if selected { WARM_GOLD_SOFT } else { c(p.muted) },
                foot,
            );
        }
    }

    fn draw_story_bible(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        // Left Roster Panel
        surf.fill_rect(BIBLE_LIST_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(BIBLE_LIST_RECT.right - 1, BIBLE_LIST_RECT.top, BIBLE_LIST_RECT.right, BIBLE_LIST_RECT.bottom),
            c(p.line),
        );

        let hdr = format!("STORY BIBLE ({})", self.doc.cards.len());
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 12, 78, &hdr, WARM_GOLD_SOFT, BIBLE_LIST_RECT);

        let (s_start, s_end) = self.doc.visible_bible_range();
        for (slot, card) in self.doc.cards[s_start..s_end].iter().enumerate() {
            let r = layout::bible_card_row_rect(slot);
            let selected = card.id == self.doc.active_card_id;
            let hovered = self.hover == Some(UiTarget::BibleRow(slot));
            let (kr, kg, kb) = card.kind.rgb();
            let k_col = Color::rgb(kr, kg, kb);

            let bg = if selected {
                mix_rgb(c(p.raised), k_col, 36)
            } else if hovered {
                c(p.raised)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(r, 6, bg);
            surf.draw_rounded_outline(r, 6, if selected { k_col } else { c(p.line) });
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 6, r.top + 7, 4, r.height() - 14), 2, k_col);

            let name_clip = Rect::from_xywh(r.left + 16, r.top + 4, r.width() - 80, 18);
            let nf = fit_text_ellipsis(Weight::Bold, 12, &card.name, name_clip.width());
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, name_clip.left, name_clip.top, &nf, c(p.text), name_clip);

            let kl = card.kind.label();
            let kw = fonts::text_width(Weight::Bold, 12, kl);
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, r.right - kw - 8, r.top + 4, kl, k_col, r);

            let role_clip = Rect::from_xywh(r.left + 16, r.top + 22, r.width() - 24, 16);
            let rf = fit_text_ellipsis(Weight::Regular, 12, &card.role, role_clip.width());
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, role_clip.left, role_clip.top, &rf, c(p.muted), role_clip);
        }

        let has_prev = self.doc.active_card_index().unwrap_or(0) > 0;
        let has_next = self
            .doc
            .active_card_index()
            .map(|i| i + 1 < self.doc.cards.len())
            .unwrap_or(false);
        self.draw_pill_btn(surf, p, layout::bible_add_char_rect(), "+Char", false, false, false, self.hover == Some(UiTarget::BibleAddChar), true);
        self.draw_pill_btn(surf, p, layout::bible_add_world_rect(), "+World", false, false, false, self.hover == Some(UiTarget::BibleAddWorld), true);
        self.draw_pill_btn(surf, p, layout::bible_dup_rect(), "Dup", false, false, false, self.hover == Some(UiTarget::BibleDup), true);
        self.draw_pill_btn(surf, p, layout::bible_up_rect(), "Move Up", false, false, false, self.hover == Some(UiTarget::BibleUp), has_prev);
        self.draw_pill_btn(surf, p, layout::bible_dn_rect(), "Move Dn", false, false, false, self.hover == Some(UiTarget::BibleDn), has_next);
        self.draw_pill_btn(surf, p, layout::bible_del_rect(), "Delete", false, false, true, self.hover == Some(UiTarget::BibleDel), self.doc.cards.len() > 1);

        // Right Dossier Editor Panel
        surf.fill_rect(BIBLE_DETAIL_RECT, mix_rgb(c(p.inset), c(p.surface), 110));
        let Some(card) = self.doc.active_card() else {
            return;
        };

        let (kr, kg, kb) = card.kind.rgb();
        let k_col = Color::rgb(kr, kg, kb);

        // Banner
        let banner = Rect::from_xywh(290, 78, 576, 38);
        surf.fill_rounded_rect(banner, 6, mix_rgb(c(p.surface), k_col, 32));
        surf.draw_rounded_outline(banner, 6, k_col);
        let b_txt = format!("{} DOSSIER  ·  {}", card.kind.label().to_ascii_uppercase(), card.name);
        let b_fit = fit_text_ellipsis(Weight::Bold, 14, &b_txt, 446);
        fonts::draw_text(surf, &self.font, Weight::Bold, 14, banner.left + 12, banner.top + 10, &b_fit, c(p.text), banner);
        self.draw_pill_btn(surf, p, layout::bible_toggle_kind_rect(), "Switch Kind", false, false, false, self.hover == Some(UiTarget::BibleToggleKind), true);

        // Helper closure for single-line dossier textboxes
        let draw_line_field = |surf: &mut SurfaceMut<'_>, label: &str, ly: i32, rect: Rect, raw: &str, ff: FocusField| {
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, rect.left, ly, label, WARM_GOLD_SOFT, BIBLE_DETAIL_RECT);
            let foc = self.doc.focus == ff;
            surf.fill_rounded_rect(rect, 5, c(p.inset));
            surf.draw_rounded_outline(rect, 5, if foc { WARM_GOLD } else { c(p.line) });
            let shown = if foc { self.ime.shown(raw) } else { String::from(raw) };
            let text_draw = if foc {
                fit_text_tail(Weight::Regular, 14, &shown, rect.width() - 18)
            } else {
                fit_text_ellipsis(Weight::Regular, 14, &shown, rect.width() - 18)
            };
            let clip = Rect::from_xywh(rect.left + 8, rect.top + 4, rect.width() - 16, rect.height() - 6);
            fonts::draw_text(surf, &self.font, Weight::Regular, 14, clip.left, rect.top + 7, &text_draw, c(p.text), clip);
            if foc {
                let cx = clip.left + fonts::text_width(Weight::Regular, 14, &text_draw) + 1;
                if cx < rect.right - 6 {
                    surf.fill_rect(Rect::from_xywh(cx, rect.top + 7, 2, 16), WARM_GOLD);
                }
            }
        };

        draw_line_field(surf, "NAME / TITLE", 122, layout::bible_name_rect(), &card.name, FocusField::BibleName);
        draw_line_field(surf, "ROLE / CATEGORY", 174, layout::bible_role_rect(), &card.role, FocusField::BibleRole);
        draw_line_field(surf, "TRAITS / TAGS", 226, layout::bible_traits_rect(), &card.traits, FocusField::BibleTraits);

        // Multi-line Lore & Character Arc Notes
        let nr = layout::bible_notes_rect();
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, nr.left, 278, "CHARACTER ARC & WORLDBUILDING LORE", WARM_GOLD_SOFT, BIBLE_DETAIL_RECT);
        let nfoc = self.doc.focus == FocusField::BibleNotes;
        surf.fill_rounded_rect(nr, 6, c(p.inset));
        surf.draw_rounded_outline(nr, 6, if nfoc { WARM_GOLD } else { c(p.line) });
        let shown_notes = if nfoc { self.ime.shown(&card.notes) } else { card.notes.clone() };
        let wrapped = wrap_clamped(Weight::Regular, 14, &shown_notes, nr.width() - 20, 8);
        for (li, line) in wrapped.iter().enumerate() {
            fonts::draw_text(surf, &self.font, Weight::Regular, 14, nr.left + 10, nr.top + 8 + (li as i32) * 21, line, c(p.text), nr);
        }
        if nfoc && !wrapped.is_empty() {
            let li = wrapped.len() - 1;
            let cx = (nr.left + 10 + fonts::text_width(Weight::Regular, 14, &wrapped[li]) + 1).min(nr.right - 8);
            surf.fill_rect(Rect::from_xywh(cx, nr.top + 9 + (li as i32) * 21, 2, 16), WARM_GOLD);
        }

        // Cross-referenced scene mention chips
        let hits = scenes_mentioning_card(&self.doc.scenes, card);
        let m_hdr = format!("APPEARS IN SCENES ({} mentions — click chip to open)", hits.len());
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, 290, 488, &m_hdr, c(p.muted), BIBLE_DETAIL_RECT);
        for (slot, &sc_idx) in hits.iter().take(MAX_MENTION_CHIPS).enumerate() {
            if let Some(sc) = self.doc.scenes.get(sc_idx) {
                let chip_r = layout::bible_mention_chip_rect(slot);
                let short_lbl = sc.title.split_whitespace().next().unwrap_or(&sc.title);
                self.draw_pill_btn(
                    surf,
                    p,
                    chip_r,
                    short_lbl,
                    false,
                    false,
                    false,
                    self.hover == Some(UiTarget::BibleMentionChip(slot)),
                    true,
                );
            }
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette, m: &NovelMetrics) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(Rect::new(0, STATUS_RECT.top, WIN_W, STATUS_RECT.top + 1), c(p.line));

        let line = format!(
            "Total {}자 (제외 {})  |  200자 원고지 {}  |  {} words · ~{}m  |  Goal {}%  |  {}",
            format_commas(m.total.chars_with_spaces),
            format_commas(m.total.chars_no_spaces),
            m.total.format_wongoji(),
            format_commas(m.total.words),
            m.total.reading_minutes,
            m.goal_pct,
            self.doc.status
        );
        let fit = fit_text_ellipsis(Weight::Regular, 12, &line, STATUS_RECT.width() - 16);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            8,
            STATUS_RECT.top + (STATUS_RECT.height() - FONT_H) / 2,
            &fit,
            c(p.text),
            STATUS_RECT,
        );
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let theme = desktop_theme();
        let p = theme.palette();
        let m = self.doc.metrics();

        let mut surf = client.surface_mut(win);
        let win_title = if self.doc.dirty {
            "NovelCraft *"
        } else {
            "NovelCraft"
        };
        widgets::draw_window_frame(&mut surf, &self.font, win_title, win.active, true);

        self.draw_toolbar(&mut surf, p);
        match self.doc.mode {
            ViewMode::Editor => {
                if !self.doc.focus_mode {
                    self.draw_binder(&mut surf, p, &m);
                }
                self.draw_editor_sheet(&mut surf, p, &m);
                if !self.doc.focus_mode {
                    self.draw_inspector(&mut surf, p, &m);
                }
            }
            ViewMode::Corkboard => self.draw_corkboard(&mut surf, p),
            ViewMode::StoryBible => self.draw_story_bible(&mut surf, p),
        }
        self.draw_status_bar(&mut surf, p, &m);

        drop(surf);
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
        "NovelCraft",
    ) else {
        return 2;
    };

    // Heap-boxed state guarantees 64 KiB bare-metal user stack safety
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
                    app.flush_ime();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log_for_dispatch = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("novelcraft"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log_for_dispatch,
                        now_ms(),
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
                    let domain_log = core::mem::replace(&mut app.doc.sem_log, log_for_dispatch);
                    semantic::merge_semantic_log(&mut app.doc.sem_log, &domain_log);
                    let _ = app.doc.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                        user_interaction = true;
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
                            if let Some(target) = layout::hit_ui(p.x, p.y, &app.doc) {
                                app.handle_ui_click(target);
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
                        } else {
                            let nh = layout::hit_ui(p.x, p.y, &app.doc);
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
                        let ts = now_ms();
                        let delta = if p.wheel > 0 { -2 } else { 2 };
                        match app.doc.mode {
                            ViewMode::Editor => {
                                if !app.doc.focus_mode && BINDER_RECT.contains_point(p.x, p.y) {
                                    app.doc.scroll_binder(if p.wheel > 0 { -1 } else { 1 });
                                    let off = app.doc.binder_scroll;
                                    app.doc.sem_log.log_human(ts, NID_BINDER_LIST, "wheel.scroll", "Binder", &format!("offset={off}"));
                                } else {
                                    app.doc.scroll_editor(delta);
                                    let ln = app.doc.editor_scroll_lines;
                                    app.doc.sem_log.log_human(ts, NID_EDITOR_BODY, "wheel.scroll", "Manuscript", &format!("line={ln}"));
                                }
                                redraw = true;
                                user_interaction = true;
                            }
                            ViewMode::Corkboard => {
                                app.doc.change_corkboard_page(if p.wheel > 0 { -1 } else { 1 });
                                let pg = app.doc.corkboard_page + 1;
                                app.doc.sem_log.log_human(ts, NID_CORK_LIST, "wheel.scroll", "Corkboard", &format!("page={pg}"));
                                redraw = true;
                                user_interaction = true;
                            }
                            ViewMode::StoryBible => {
                                app.doc.scroll_bible(if p.wheel > 0 { -1 } else { 1 });
                                let off = app.doc.bible_scroll;
                                app.doc.sem_log.log_human(ts, NID_BIBLE_LIST, "wheel.scroll", "Story Bible", &format!("offset={off}"));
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
