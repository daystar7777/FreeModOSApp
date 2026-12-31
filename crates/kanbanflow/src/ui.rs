//! KanbanFlow — Native FreeModOS `uitk` bare-metal UI renderer & event loop.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, Linear-inspired dark-glass aesthetic (`desktop_theme().palette()`),
//! strict `uitk::fonts::text_width` truncation/wrapping (zero overflow), Sprint Burndown
//! bar/sparkline, WIP warning badges, and full `FieldIme` + OS-Native Semantic UI.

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
    MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
    POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_TAB, VK_UP, WS_VISIBLE,
};

use crate::engine::{now_ms, BoardDocument, MAX_VISIBLE_PER_COL};
use crate::layout::{
    self, UiTarget, BOARD_RECT, INSPECTOR_RECT, RIBBON_RECT, STATUS_RECT, TOOLBAR_RECT, WIN_H,
    WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    Card, Column, FocusField, Priority, PriorityFilter, SprintMetrics, Tag, TagFilter,
    BURNDOWN_DAYS, COLUMN_COUNT, STORY_POINTS, SUBTASK_COUNT,
};
use crate::semantic::{
    self, NID_ADD_CARD, NID_APP_CTL, NID_CARD_SLOT_BASE, NID_COL_ADD_BASE,
    NID_COL_SCROLL_AREA_BASE, NID_COL_SCROLL_DN_BASE, NID_COL_SCROLL_UP_BASE, NID_DEL_CARD,
    NID_DUP_CARD, NID_EXPORT_CSV, NID_EXPORT_MD, NID_EXPORT_PDF, NID_FILTER_PRI_BASE,
    NID_FILTER_TAG_BASE, NID_INSP_ASSIGNEE, NID_INSP_DESC, NID_INSP_DUE, NID_INSP_PRI_BASE,
    NID_INSP_PTS_BASE, NID_INSP_SUBTASK_BASE, NID_INSP_TAG_BASE, NID_INSP_TITLE, NID_LOAD_JSON,
    NID_MOVE_DOWN, NID_MOVE_LEFT, NID_MOVE_RIGHT, NID_MOVE_UP, NID_REDO, NID_RELOAD_DEMO,
    NID_RESET_FILTERS, NID_SAVE_JSON, NID_SEARCH, NID_UNDO,
};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

/// Mix two colors in pure integer arithmetic (`alpha` out of 255 of `fg` over `bg`).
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

/// Draw a pure-integer Bresenham line clipped to `clip`.
fn draw_line_clipped(
    surf: &mut SurfaceMut<'_>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    color: Color,
    thick: bool,
    clip: Rect,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut guard = 0;
    while guard < 1024 {
        guard += 1;
        if clip.contains_point(x0, y0) {
            surf.fill_rect(Rect::from_xywh(x0, y0, 1, 1), color);
            if thick && clip.contains_point(x0, y0 + 1) {
                surf.fill_rect(Rect::from_xywh(x0, y0 + 1, 1, 1), color);
            }
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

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
    out.push_str(ell);
    out
}

/// Fit the trailing tail of a focused editable text field (so the caret end stays visible).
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

/// Word-wrap UTF-8 text into at most `max_lines` lines whose measured width stays
/// strictly within `max_w`, applying `...` ellipsis if truncated on the last line.
fn wrap_text_measured(
    weight: Weight,
    px: u16,
    text: &str,
    max_w: i32,
    max_lines: usize,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    if max_w <= 6 || max_lines == 0 || text.is_empty() {
        return lines;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return lines;
    }

    let mut cur = String::new();
    let mut idx = 0usize;
    while idx < words.len() {
        let word = words[idx];
        let cand = if cur.is_empty() {
            String::from(word)
        } else {
            format!("{cur} {word}")
        };
        if fonts::text_width(weight, px, &cand) <= max_w {
            cur = cand;
            idx += 1;
            continue;
        }
        if !cur.is_empty() {
            if lines.len() + 1 == max_lines {
                // Last line: pack remaining text and ellipsis-truncate cleanly
                let rest = words[idx..].join(" ");
                let combined = format!("{cur} {rest}");
                lines.push(fit_text_ellipsis(weight, px, &combined, max_w));
                return lines;
            }
            lines.push(cur);
            cur = String::new();
        } else {
            // Single word wider than max_w
            let fitted = fit_text_ellipsis(weight, px, word, max_w);
            lines.push(fitted);
            idx += 1;
            if lines.len() >= max_lines {
                return lines;
            }
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(cur);
    }
    lines
}

pub struct App {
    doc: BoardDocument,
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
            doc: BoardDocument::new(),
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
            FocusField::Search => {
                self.ime.flush(&mut self.doc.search_query);
                self.doc.col_scroll = [0; COLUMN_COUNT];
                self.doc.ensure_visible_selection_after_filter();
            }
            FocusField::Title => {
                if let Some(card) = self.doc.selected_card_mut() {
                    self.ime.flush(&mut card.title);
                }
            }
            FocusField::Assignee => {
                if let Some(card) = self.doc.selected_card_mut() {
                    self.ime.flush(&mut card.assignee);
                }
            }
            FocusField::DueDate => {
                if let Some(card) = self.doc.selected_card_mut() {
                    self.ime.flush(&mut card.due_date);
                }
            }
            FocusField::Description => {
                if let Some(card) = self.doc.selected_card_mut() {
                    self.ime.flush(&mut card.description);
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
            "kanbanflow",
            reason,
        );
        let _ = self.doc.sem_log.flush_to_os(client, wid);
    }

    fn handle_ui_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        match target {
            UiTarget::SearchInput => {
                self.set_focus(FocusField::Search);
                self.doc.status = String::from("Filtering cards by search text...");
                self.doc.sem_log.log_human(ts, NID_SEARCH, "focus", "Search Cards", "");
                return;
            }
            UiTarget::InspTitle => {
                if self.doc.selected_card().is_some() {
                    self.set_focus(FocusField::Title);
                    self.doc.status = String::from("Editing card title (Enter=done, Tab=next)");
                    self.doc.sem_log.log_human(ts, NID_INSP_TITLE, "focus", "Card Title", "");
                }
                return;
            }
            UiTarget::InspAssignee => {
                if self.doc.selected_card().is_some() {
                    self.set_focus(FocusField::Assignee);
                    self.doc.status = String::from("Editing assignee (Enter=done, Tab=next)");
                    self.doc.sem_log.log_human(ts, NID_INSP_ASSIGNEE, "focus", "Card Assignee", "");
                }
                return;
            }
            UiTarget::InspDueDate => {
                if self.doc.selected_card().is_some() {
                    self.set_focus(FocusField::DueDate);
                    self.doc.status = String::from("Editing due date (YYYY-MM-DD)");
                    self.doc.sem_log.log_human(ts, NID_INSP_DUE, "focus", "Card Due Date", "");
                }
                return;
            }
            UiTarget::InspDesc => {
                if self.doc.selected_card().is_some() {
                    self.set_focus(FocusField::Description);
                    self.doc.status = String::from("Editing card notes (Enter=done)");
                    self.doc.sem_log.log_human(ts, NID_INSP_DESC, "focus", "Card Description", "");
                }
                return;
            }
            _ => {
                self.set_focus(FocusField::None);
            }
        }

        match target {
            UiTarget::AddCard => {
                self.doc.add_card();
                self.doc.sem_log.log_human(ts, NID_ADD_CARD, "click", "Add Card", &self.doc.status.clone());
            }
            UiTarget::Undo => {
                self.doc.undo();
                self.doc.sem_log.log_human(ts, NID_UNDO, "click", "Undo", &self.doc.status.clone());
            }
            UiTarget::Redo => {
                self.doc.redo();
                self.doc.sem_log.log_human(ts, NID_REDO, "click", "Redo", &self.doc.status.clone());
            }
            UiTarget::SaveJson => {
                if let Err(e) = self.doc.save_json_to_fs_as(&mut self.fs, LogActor::Human) {
                    self.doc.status = format!("Save failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_SAVE_JSON, "click", "Save Board", &self.doc.status.clone());
            }
            UiTarget::LoadJson => {
                if let Err(e) = self.doc.load_json_from_fs_as(&self.fs, LogActor::Human) {
                    self.doc.status = format!("Load failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_LOAD_JSON, "click", "Load Board", &self.doc.status.clone());
            }
            UiTarget::ExportMd => {
                if let Err(e) = self.doc.export_markdown_to_fs_as(&mut self.fs, LogActor::Human) {
                    self.doc.status = format!("Markdown export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_MD, "click", "Export MD", &self.doc.status.clone());
            }
            UiTarget::ExportCsv => {
                if let Err(e) = self.doc.export_csv_to_fs_as(&mut self.fs, LogActor::Human) {
                    self.doc.status = format!("CSV export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_CSV, "click", "Export CSV", &self.doc.status.clone());
            }
            UiTarget::ExportPdf => {
                if let Err(e) = self.doc.export_pdf_to_fs_as(&mut self.fs, LogActor::Human) {
                    self.doc.status = format!("PDF export failed: {e}");
                }
                self.doc.sem_log.log_human(ts, NID_EXPORT_PDF, "click", "Export PDF", &self.doc.status.clone());
            }
            UiTarget::ReloadDemo => {
                self.doc.reload_showcase();
                self.doc.sem_log.log_human(ts, NID_RELOAD_DEMO, "click", "Reload Demo", "showcase");
            }
            UiTarget::FilterPriority(i) => {
                if let Some(&pf) = PriorityFilter::ALL_MODES.get(i) {
                    self.doc.set_priority_filter(pf);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_FILTER_PRI_BASE + i as u32,
                        "click",
                        "Filter Priority",
                        pf.label(),
                    );
                }
            }
            UiTarget::ResetFilters => {
                self.doc.reset_filters();
                self.doc.sem_log.log_human(ts, NID_RESET_FILTERS, "click", "Reset Filters", "cleared");
            }
            UiTarget::FilterTag(i) => {
                if let Some(&tf) = TagFilter::ALL_MODES.get(i) {
                    self.doc.set_tag_filter(tf);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_FILTER_TAG_BASE + i as u32,
                        "click",
                        "Filter Tag",
                        tf.label(),
                    );
                }
            }
            UiTarget::ColAdd(ci) => {
                let col = Column::from_index(ci);
                self.doc.add_card_in_column(col);
                self.doc.sem_log.log_human(
                    ts,
                    NID_COL_ADD_BASE + ci as u32,
                    "click",
                    col.name(),
                    &self.doc.status.clone(),
                );
            }
            UiTarget::CardSlot(ci, slot) => {
                let vis = self.doc.visible_ids_in_col(Column::from_index(ci));
                if let Some(&id) = vis.get(slot) {
                    self.doc.select_card(id);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_CARD_SLOT_BASE + (ci * MAX_VISIBLE_PER_COL + slot) as u32,
                        "select",
                        "Card",
                        &format!("id={id}"),
                    );
                }
            }
            UiTarget::ColScrollUp(ci) => {
                let col = Column::from_index(ci);
                self.doc.scroll_column(col, -1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_COL_SCROLL_UP_BASE + ci as u32,
                    "scroll",
                    col.name(),
                    &format!("offset={}", self.doc.col_scroll[ci]),
                );
            }
            UiTarget::ColScrollDown(ci) => {
                let col = Column::from_index(ci);
                self.doc.scroll_column(col, 1);
                self.doc.sem_log.log_human(
                    ts,
                    NID_COL_SCROLL_DN_BASE + ci as u32,
                    "scroll",
                    col.name(),
                    &format!("offset={}", self.doc.col_scroll[ci]),
                );
            }
            UiTarget::MoveLeft => {
                self.doc.move_selected_left();
                self.doc.sem_log.log_human(ts, NID_MOVE_LEFT, "click", "Move Left", &self.doc.status.clone());
            }
            UiTarget::MoveRight => {
                self.doc.move_selected_right();
                self.doc.sem_log.log_human(ts, NID_MOVE_RIGHT, "click", "Move Right", &self.doc.status.clone());
            }
            UiTarget::MoveUp => {
                self.doc.move_selected_up();
                self.doc.sem_log.log_human(ts, NID_MOVE_UP, "click", "Move Up", &self.doc.status.clone());
            }
            UiTarget::MoveDown => {
                self.doc.move_selected_down();
                self.doc.sem_log.log_human(ts, NID_MOVE_DOWN, "click", "Move Down", &self.doc.status.clone());
            }
            UiTarget::DupCard => {
                self.doc.duplicate_selected();
                self.doc.sem_log.log_human(ts, NID_DUP_CARD, "click", "Duplicate", &self.doc.status.clone());
            }
            UiTarget::DelCard => {
                self.doc.delete_selected();
                self.doc.sem_log.log_human(ts, NID_DEL_CARD, "click", "Delete", &self.doc.status.clone());
            }
            UiTarget::InspPriority(i) => {
                let pri = Priority::from_index(i);
                self.doc.set_selected_priority(pri);
                self.doc.sem_log.log_human(
                    ts,
                    NID_INSP_PRI_BASE + i as u32,
                    "click",
                    "Priority",
                    pri.code(),
                );
            }
            UiTarget::InspTag(i) => {
                let tag = Tag::from_index(i);
                self.doc.set_selected_tag(tag);
                self.doc.sem_log.log_human(
                    ts,
                    NID_INSP_TAG_BASE + i as u32,
                    "click",
                    "Tag",
                    tag.name(),
                );
            }
            UiTarget::InspPoints(i) => {
                if let Some(&pts) = STORY_POINTS.get(i) {
                    self.doc.set_selected_points(pts);
                    self.doc.sem_log.log_human(
                        ts,
                        NID_INSP_PTS_BASE + i as u32,
                        "click",
                        "Story Points",
                        &format!("{pts}pt"),
                    );
                }
            }
            UiTarget::InspSubtask(i) => {
                self.doc.toggle_subtask(i);
                self.doc.sem_log.log_human(
                    ts,
                    NID_INSP_SUBTASK_BASE + i as u32,
                    "toggle",
                    "Subtask",
                    &self.doc.status.clone(),
                );
            }
            UiTarget::SearchInput
            | UiTarget::InspTitle
            | UiTarget::InspAssignee
            | UiTarget::InspDueDate
            | UiTarget::InspDesc => {}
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
        let max_bytes = match field {
            FocusField::Search => 48,
            FocusField::Title => 96,
            FocusField::Assignee => 40,
            FocusField::DueDate => 20,
            FocusField::Description => 220,
            FocusField::None => return false,
        };

        if field == FocusField::Search {
            self.ime.sync(&mut self.doc.search_query, input);
            let changed = if is_backspace {
                self.ime.backspace(&mut self.doc.search_query);
                true
            } else {
                self.ime
                    .key(&mut self.doc.search_query, vk, mods, max_bytes)
                    .is_some()
            };
            if changed {
                self.doc.col_scroll = [0; COLUMN_COUNT];
                self.doc.ensure_visible_selection_after_filter();
            }
            return changed;
        }

        let Some(idx) = self.doc.selected_index() else {
            return false;
        };

        fn card_field_mut<'a>(cards: &'a mut [Card], i: usize, field: FocusField) -> &'a mut String {
            match field {
                FocusField::Title => &mut cards[i].title,
                FocusField::Assignee => &mut cards[i].assignee,
                FocusField::DueDate => &mut cards[i].due_date,
                _ => &mut cards[i].description,
            }
        }

        if is_backspace {
            if self.edit_undo_armed {
                self.doc.push_undo();
                self.edit_undo_armed = false;
            }
            let target = card_field_mut(&mut self.doc.cards, idx, field);
            self.ime.sync(target, input);
            self.ime.backspace(target);
            self.doc.dirty = true;
            return true;
        }

        let before = card_field_mut(&mut self.doc.cards, idx, field).clone();
        let target = card_field_mut(&mut self.doc.cards, idx, field);
        self.ime.sync(target, input);
        let ok = self.ime.key(target, vk, mods, max_bytes).is_some();
        if ok {
            if self.edit_undo_armed {
                let after = core::mem::replace(card_field_mut(&mut self.doc.cards, idx, field), before);
                self.doc.push_undo();
                *card_field_mut(&mut self.doc.cards, idx, field) = after;
                self.edit_undo_armed = false;
            }
            self.doc.dirty = true;
        }
        ok
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        // Global Ctrl shortcuts work even while editing a field
        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'z' => {
                        self.flush_ime();
                        let ok = self.doc.undo();
                        self.doc.sem_log.log_human(ts, NID_UNDO, "key.shortcut", "Ctrl+Z", &self.doc.status.clone());
                        return ok;
                    }
                    b'y' => {
                        self.flush_ime();
                        let ok = self.doc.redo();
                        self.doc.sem_log.log_human(ts, NID_REDO, "key.shortcut", "Ctrl+Y", &self.doc.status.clone());
                        return ok;
                    }
                    b'n' => {
                        self.flush_ime();
                        self.doc.add_card();
                        self.set_focus(FocusField::Title);
                        self.doc.sem_log.log_human(ts, NID_ADD_CARD, "key.shortcut", "Ctrl+N", &self.doc.status.clone());
                        return true;
                    }
                    b'd' => {
                        self.flush_ime();
                        self.doc.duplicate_selected();
                        self.doc.sem_log.log_human(ts, NID_DUP_CARD, "key.shortcut", "Ctrl+D", &self.doc.status.clone());
                        return true;
                    }
                    b's' => {
                        self.flush_ime();
                        if let Err(e) = self.doc.save_json_to_fs_as(&mut self.fs, LogActor::Human) {
                            self.doc.status = format!("Save failed: {e}");
                        }
                        self.doc.sem_log.log_human(ts, NID_SAVE_JSON, "key.shortcut", "Ctrl+S", &self.doc.status.clone());
                        return true;
                    }
                    b'f' => {
                        self.set_focus(FocusField::Search);
                        self.doc.sem_log.log_human(ts, NID_SEARCH, "key.shortcut", "Ctrl+F", "focus search");
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        if vk == VK_TAB {
            let next = match self.doc.focus {
                FocusField::None => FocusField::Title,
                FocusField::Title => FocusField::Assignee,
                FocusField::Assignee => FocusField::DueDate,
                FocusField::DueDate => FocusField::Description,
                FocusField::Description => FocusField::Search,
                FocusField::Search => FocusField::None,
            };
            self.set_focus(next);
            return true;
        }

        // Focused text editing mode
        if self.doc.focus != FocusField::None {
            let field = self.doc.focus;
            let field_nid = match field {
                FocusField::Search => NID_SEARCH,
                FocusField::Title => NID_INSP_TITLE,
                FocusField::Assignee => NID_INSP_ASSIGNEE,
                FocusField::DueDate => NID_INSP_DUE,
                FocusField::Description => NID_INSP_DESC,
                FocusField::None => 0,
            };
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    self.set_focus(FocusField::None);
                    self.doc.sem_log.log_human(ts, field_nid, "edit.commit", "field", "done");
                    return true;
                }
                VK_BACK => {
                    let ok = self.apply_text_key(field, vk, mods, input, true);
                    if ok {
                        self.doc.sem_log.log_human(ts, field_nid, "edit.type", "field", "backspace");
                    }
                    return ok;
                }
                _ => {
                    let ok = self.apply_text_key(field, vk, mods, input, false);
                    if ok {
                        self.doc.sem_log.log_human(ts, field_nid, "edit.type", "field", "char");
                    }
                    return ok;
                }
            }
        }

        // Board navigation & fast shortcuts
        match vk {
            VK_LEFT => {
                if shift {
                    let ok = self.doc.move_selected_left();
                    self.doc.sem_log.log_human(ts, NID_MOVE_LEFT, "key.move", "Shift+Left", &self.doc.status.clone());
                    return ok;
                }
                self.doc.select_adjacent_column(-1);
                self.doc.sem_log.log_human(ts, NID_APP_CTL, "key.nav", "Left", &self.doc.status.clone());
                return true;
            }
            VK_RIGHT => {
                if shift {
                    let ok = self.doc.move_selected_right();
                    self.doc.sem_log.log_human(ts, NID_MOVE_RIGHT, "key.move", "Shift+Right", &self.doc.status.clone());
                    return ok;
                }
                self.doc.select_adjacent_column(1);
                self.doc.sem_log.log_human(ts, NID_APP_CTL, "key.nav", "Right", &self.doc.status.clone());
                return true;
            }
            VK_UP => {
                if shift {
                    let ok = self.doc.move_selected_up();
                    self.doc.sem_log.log_human(ts, NID_MOVE_UP, "key.move", "Shift+Up", &self.doc.status.clone());
                    return ok;
                }
                self.doc.select_prev_in_column();
                self.doc.sem_log.log_human(ts, NID_APP_CTL, "key.nav", "Up", &self.doc.status.clone());
                return true;
            }
            VK_DOWN => {
                if shift {
                    let ok = self.doc.move_selected_down();
                    self.doc.sem_log.log_human(ts, NID_MOVE_DOWN, "key.move", "Shift+Down", &self.doc.status.clone());
                    return ok;
                }
                self.doc.select_next_in_column();
                self.doc.sem_log.log_human(ts, NID_APP_CTL, "key.nav", "Down", &self.doc.status.clone());
                return true;
            }
            VK_DELETE => {
                let ok = self.doc.delete_selected();
                self.doc.sem_log.log_human(ts, NID_DEL_CARD, "key.shortcut", "Delete", &self.doc.status.clone());
                return ok;
            }
            VK_ESCAPE => {
                if self.doc.has_active_filter() {
                    self.doc.reset_filters();
                    self.doc.sem_log.log_human(ts, NID_RESET_FILTERS, "key.shortcut", "Escape", "reset filters");
                    return true;
                }
                return false;
            }
            _ => {}
        }

        if let Some(b) = vk_to_ascii(vk, 0) {
            match b {
                b'[' => {
                    let ok = self.doc.move_selected_left();
                    self.doc.sem_log.log_human(ts, NID_MOVE_LEFT, "key.move", "[", &self.doc.status.clone());
                    return ok;
                }
                b']' => {
                    let ok = self.doc.move_selected_right();
                    self.doc.sem_log.log_human(ts, NID_MOVE_RIGHT, "key.move", "]", &self.doc.status.clone());
                    return ok;
                }
                b'k' | b'K' => {
                    let ok = self.doc.move_selected_up();
                    self.doc.sem_log.log_human(ts, NID_MOVE_UP, "key.move", "k", &self.doc.status.clone());
                    return ok;
                }
                b'j' | b'J' => {
                    let ok = self.doc.move_selected_down();
                    self.doc.sem_log.log_human(ts, NID_MOVE_DOWN, "key.move", "j", &self.doc.status.clone());
                    return ok;
                }
                b'/' => {
                    self.set_focus(FocusField::Search);
                    self.doc.sem_log.log_human(ts, NID_SEARCH, "key.shortcut", "/", "focus search");
                    return true;
                }
                b'1' => {
                    let ok = self.doc.toggle_subtask(0);
                    self.doc.sem_log.log_human(ts, NID_INSP_SUBTASK_BASE, "key.toggle", "1", &self.doc.status.clone());
                    return ok;
                }
                b'2' => {
                    let ok = self.doc.toggle_subtask(1);
                    self.doc.sem_log.log_human(ts, NID_INSP_SUBTASK_BASE + 1, "key.toggle", "2", &self.doc.status.clone());
                    return ok;
                }
                b'3' => {
                    let ok = self.doc.toggle_subtask(2);
                    self.doc.sem_log.log_human(ts, NID_INSP_SUBTASK_BASE + 2, "key.toggle", "3", &self.doc.status.clone());
                    return ok;
                }
                _ => {}
            }
        }

        false
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, &self.doc) {
            Some(
                UiTarget::SearchInput
                | UiTarget::InspTitle
                | UiTarget::InspAssignee
                | UiTarget::InspDueDate
                | UiTarget::InspDesc,
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    // ========================================================================
    // Rendering (Linear-Inspired Dark-Glass Aesthetic, Pure Integer)
    // ========================================================================

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = if self.doc.dirty {
            "KanbanFlow - FreeModOS v0.8 Launch Sprint *"
        } else {
            "KanbanFlow - FreeModOS v0.8 Launch Sprint"
        };
        widgets::draw_window_frame_themed(
            &mut surf,
            &self.font,
            title,
            win.active,
            true,
            appearance,
        );

        let metrics = self.doc.metrics();
        self.draw_toolbar(&mut surf, p);
        self.draw_ribbon(&mut surf, p, &metrics);
        self.draw_board(&mut surf, p, &metrics);
        self.draw_inspector(&mut surf, p);
        self.draw_status_bar(&mut surf, p, &metrics);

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
        accent_override: Option<Color>,
        p: &gui_core::appearance::Palette,
    ) {
        let accent = accent_override.unwrap_or_else(|| c(p.accent));
        let bg = if active {
            if let Some(ov) = accent_override {
                mix_rgb(c(p.inset), ov, 92)
            } else {
                c(p.selection)
            }
        } else if hovered && enabled {
            c(p.raised)
        } else {
            c(p.surface)
        };
        let border = if active {
            accent
        } else if hovered && enabled {
            c(p.accent)
        } else {
            c(p.line)
        };
        let ink = if !enabled {
            c(p.muted)
        } else if active {
            if accent_override.is_some() {
                Color::rgb(248, 250, 252)
            } else {
                c(p.on_selection)
            }
        } else {
            c(p.text)
        };

        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);

        let weight = if active { Weight::Bold } else { Weight::Regular };
        let fitted = fit_text_ellipsis(weight, 12, label, rect.width() - 8);
        let tw = fonts::text_width(weight, 12, &fitted);
        let tx = rect.left + (rect.width() - tw) / 2;
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, &self.font, weight, 12, tx, ty, &fitted, ink, rect);
    }

    fn draw_textbox_single(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        text: &str,
        placeholder: &str,
        focused: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let bg = c(p.inset);
        let border = if focused { c(p.accent) } else { c(p.line) };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);

        let shown_owned = if focused {
            self.ime.shown(text)
        } else {
            String::from(text)
        };
        let is_empty = shown_owned.is_empty();
        let display_raw = if is_empty && !focused {
            String::from(placeholder)
        } else if focused {
            format!("{shown_owned}|")
        } else {
            shown_owned
        };
        let inner_w = rect.width() - 10;
        let fitted = if focused {
            fit_text_tail(Weight::Regular, 12, &display_raw, inner_w)
        } else {
            fit_text_ellipsis(Weight::Regular, 12, &display_raw, inner_w)
        };
        let ink = if is_empty && !focused {
            c(p.muted)
        } else {
            c(p.text)
        };
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            rect.left + 5,
            ty,
            &fitted,
            ink,
            rect,
        );
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(TOOLBAR_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(0, TOOLBAR_RECT.bottom - 1, WIN_W, TOOLBAR_RECT.bottom),
            c(p.line),
        );

        self.draw_pill(
            surf,
            layout::add_card_rect(),
            "+ Card",
            true,
            true,
            self.hover == Some(UiTarget::AddCard),
            Some(Color::rgb(99, 102, 241)),
            p,
        );
        self.draw_pill(
            surf,
            layout::undo_rect(),
            "Undo",
            false,
            self.doc.can_undo(),
            self.hover == Some(UiTarget::Undo),
            None,
            p,
        );
        self.draw_pill(
            surf,
            layout::redo_rect(),
            "Redo",
            false,
            self.doc.can_redo(),
            self.hover == Some(UiTarget::Redo),
            None,
            p,
        );

        // Subtle divider
        surf.fill_rect(Rect::from_xywh(161, 41, 1, 18), c(p.line));

        self.draw_pill(
            surf,
            layout::save_json_rect(),
            "Save",
            false,
            true,
            self.hover == Some(UiTarget::SaveJson),
            None,
            p,
        );
        self.draw_pill(
            surf,
            layout::load_json_rect(),
            "Load",
            false,
            true,
            self.hover == Some(UiTarget::LoadJson),
            None,
            p,
        );
        self.draw_pill(
            surf,
            layout::export_md_rect(),
            "MD",
            false,
            true,
            self.hover == Some(UiTarget::ExportMd),
            None,
            p,
        );
        self.draw_pill(
            surf,
            layout::export_csv_rect(),
            "CSV",
            false,
            true,
            self.hover == Some(UiTarget::ExportCsv),
            None,
            p,
        );
        self.draw_pill(
            surf,
            layout::export_pdf_rect(),
            "PDF",
            false,
            true,
            self.hover == Some(UiTarget::ExportPdf),
            None,
            p,
        );
        self.draw_pill(
            surf,
            layout::reload_demo_rect(),
            "Demo",
            false,
            true,
            self.hover == Some(UiTarget::ReloadDemo),
            None,
            p,
        );

        surf.fill_rect(Rect::from_xywh(446, 41, 1, 18), c(p.line));

        self.draw_textbox_single(
            surf,
            layout::search_rect(),
            &self.doc.search_query,
            "Search cards (key, title, tag)...",
            self.doc.focus == FocusField::Search,
            p,
        );

        for (i, &pf) in PriorityFilter::ALL_MODES.iter().enumerate() {
            let ov = match pf {
                PriorityFilter::P0 => Some(c(Priority::P0.color_rgb())),
                PriorityFilter::P1 => Some(c(Priority::P1.color_rgb())),
                PriorityFilter::All => None,
            };
            self.draw_pill(
                surf,
                layout::filter_pri_rect(i),
                pf.label(),
                self.doc.priority_filter == pf,
                true,
                self.hover == Some(UiTarget::FilterPriority(i)),
                ov,
                p,
            );
        }

        self.draw_pill(
            surf,
            layout::reset_filters_rect(),
            "Reset Filters",
            false,
            self.doc.has_active_filter(),
            self.hover == Some(UiTarget::ResetFilters),
            None,
            p,
        );
    }

    fn draw_ribbon(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        m: &SprintMetrics,
    ) {
        surf.fill_rect(RIBBON_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(0, RIBBON_RECT.bottom - 1, WIN_W, RIBBON_RECT.bottom),
            c(p.line),
        );

        // Sprint Title heading (left top)
        let title_clip = Rect::from_xywh(8, 72, 318, 22);
        let fitted_name = fit_text_ellipsis(Weight::Bold, 14, &self.doc.board_name, 314);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            14,
            10,
            75,
            &fitted_name,
            c(p.text),
            title_clip,
        );

        // Visible card ratio pill on left top-right
        let count_rect = Rect::from_xywh(334, 73, 90, 20);
        surf.fill_rounded_rect(count_rect, 4, c(p.inset));
        surf.draw_rounded_outline(count_rect, 4, c(p.line));
        let vis_lbl = format!("{}/{} shown", m.visible_cards, m.total_cards);
        let vis_fit = fit_text_ellipsis(Weight::Regular, 12, &vis_lbl, count_rect.width() - 8);
        let vtw = fonts::text_width(Weight::Regular, 12, &vis_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            count_rect.left + (count_rect.width() - vtw) / 2,
            count_rect.top + (count_rect.height() - FONT_H) / 2,
            &vis_fit,
            c(p.muted),
            count_rect,
        );

        // Tag Filter Pills (left bottom)
        for (i, &tf) in TagFilter::ALL_MODES.iter().enumerate() {
            let ov = match tf {
                TagFilter::Only(tag) => Some(c(tag.color_rgb())),
                TagFilter::All => None,
            };
            self.draw_pill(
                surf,
                layout::filter_tag_rect(i),
                tf.label(),
                self.doc.tag_filter == tf,
                true,
                self.hover == Some(UiTarget::FilterTag(i)),
                ov,
                p,
            );
        }

        // WIP Status Pill
        let wip_r = layout::wip_badge_rect();
        let (wip_bg, wip_bd, wip_ink, wip_txt) = if m.wip_exceeded {
            (
                mix_rgb(c(p.inset), Color::rgb(244, 63, 94), 95),
                Color::rgb(244, 63, 94),
                Color::rgb(255, 241, 242),
                format!("WIP {}/{} !", m.in_progress_count, m.wip_limit),
            )
        } else {
            (
                mix_rgb(c(p.inset), Color::rgb(16, 185, 129), 52),
                Color::rgb(52, 211, 153),
                c(p.text),
                format!("WIP {}/{} OK", m.in_progress_count, m.wip_limit),
            )
        };
        surf.fill_rounded_rect(wip_r, 4, wip_bg);
        surf.draw_rounded_outline(wip_r, 4, wip_bd);
        let wip_fit = fit_text_ellipsis(Weight::Bold, 12, &wip_txt, wip_r.width() - 8);
        let wtw = fonts::text_width(Weight::Bold, 12, &wip_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            wip_r.left + (wip_r.width() - wtw) / 2,
            wip_r.top + (wip_r.height() - FONT_H) / 2,
            &wip_fit,
            wip_ink,
            wip_r,
        );

        // Right Sprint Metrics + Burndown Container
        let mr = layout::sprint_metrics_rect();
        surf.fill_rounded_rect(mr, 6, c(p.inset));
        surf.draw_rounded_outline(mr, 6, c(p.line));

        // Left half of metrics box: Completion % + Progress bar + Subtasks
        let kr = layout::sprint_kpi_rect();
        let pts_line = format!(
            "Sprint {}/{} pts ({}%)",
            m.done_points, m.total_points, m.completion_pct
        );
        let pts_fit = fit_text_ellipsis(Weight::Bold, 12, &pts_line, kr.width() - 8);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            kr.left + 4,
            kr.top + 1,
            &pts_fit,
            c(p.text),
            kr,
        );

        let bar_bg = Rect::from_xywh(kr.left + 4, kr.top + 20, kr.width() - 8, 8);
        surf.fill_rounded_rect(bar_bg, 4, c(p.surface));
        surf.draw_rounded_outline(bar_bg, 4, c(p.line));
        let fill_w = if m.total_points > 0 {
            ((bar_bg.width() * m.done_points as i32) / m.total_points as i32).clamp(0, bar_bg.width())
        } else {
            0
        };
        if fill_w > 0 {
            surf.fill_rounded_rect(
                Rect::from_xywh(bar_bg.left, bar_bg.top, fill_w.max(4), bar_bg.height()),
                4,
                Color::rgb(52, 211, 153),
            );
        }

        let sub_line = format!(
            "Done {}/{}  |  Tasks {}/{}",
            m.done_cards, m.total_cards, m.subtasks_done, m.subtasks_total
        );
        let sub_fit = fit_text_ellipsis(Weight::Regular, 12, &sub_line, kr.width() - 8);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            kr.left + 4,
            kr.top + 30,
            &sub_fit,
            c(p.muted),
            kr,
        );

        // Vertical divider inside metrics box
        surf.fill_rect(Rect::from_xywh(618, 77, 1, 40), c(p.line));

        // Right half: Crisp Sprint Burndown Bar + Sparkline
        let br = layout::burndown_rect();
        let bd_hdr = format!("Burndown  Rem {}p", m.remaining_points);
        let bd_fit = fit_text_ellipsis(Weight::Bold, 12, &bd_hdr, br.width() - 8);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            br.left + 4,
            br.top,
            &bd_fit,
            c(p.accent),
            br,
        );

        let plot = Rect::from_xywh(br.left + 6, br.top + 16, br.width() - 12, 26);
        surf.fill_rounded_rect(plot, 3, c(p.surface));

        let max_pts = m.total_points.max(1) as i32;
        let step_w = plot.width() / (BURNDOWN_DAYS as i32);
        let mut pts_xy = [(0i32, 0i32); BURNDOWN_DAYS];

        for d in 0..BURNDOWN_DAYS {
            let bx = plot.left + 4 + (d as i32) * step_w;
            let bw = (step_w - 6).max(6);
            let rem = m.burndown_actual[d] as i32;
            let bh = ((rem * (plot.height() - 4)) / max_pts).clamp(2, plot.height() - 4);
            let by = plot.bottom - 2 - bh;
            let bar_col = if d < m.current_day_idx {
                mix_rgb(c(p.surface), Color::rgb(99, 102, 241), 130)
            } else if d == m.current_day_idx {
                Color::rgb(56, 189, 248)
            } else {
                mix_rgb(c(p.surface), Color::rgb(148, 163, 184), 80)
            };
            surf.fill_rounded_rect(Rect::from_xywh(bx, by, bw, bh), 2, bar_col);
            pts_xy[d] = (bx + bw / 2, by);
        }

        // Ideal diagonal line (subtle slate)
        draw_line_clipped(
            surf,
            pts_xy[0].0,
            plot.top + 2,
            pts_xy[BURNDOWN_DAYS - 1].0,
            plot.bottom - 3,
            c(p.muted),
            false,
            plot,
        );

        // Actual burndown sparkline polyline
        for d in 0..(BURNDOWN_DAYS - 1) {
            let col = if d < m.current_day_idx {
                Color::rgb(129, 140, 248)
            } else {
                Color::rgb(56, 189, 248)
            };
            draw_line_clipped(
                surf,
                pts_xy[d].0,
                pts_xy[d].1,
                pts_xy[d + 1].0,
                pts_xy[d + 1].1,
                col,
                true,
                plot,
            );
        }
        // Highlight current day marker dot
        let (tx, ty) = pts_xy[m.current_day_idx];
        surf.fill_circle(tx, ty, 3, Color::rgb(52, 211, 153), plot);
    }

    fn draw_board(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        m: &SprintMetrics,
    ) {
        surf.fill_rect(BOARD_RECT, c(p.inset));

        for col in Column::ALL {
            let ci = col.index();
            let lane = layout::col_panel_rect(ci);
            let is_wip_warn = col == Column::InProgress && m.wip_exceeded;

            let lane_bg = if is_wip_warn {
                mix_rgb(c(p.surface), Color::rgb(244, 63, 94), 22)
            } else {
                c(p.surface)
            };
            let lane_bd = if is_wip_warn {
                Color::rgb(244, 63, 94)
            } else {
                c(p.line)
            };
            surf.fill_rounded_rect(lane, 6, lane_bg);
            surf.draw_rounded_outline(lane, 6, lane_bd);

            // Column accent top stripe (2px)
            let stripe_col = if is_wip_warn {
                Color::rgb(244, 63, 94)
            } else {
                c(col.accent_rgb())
            };
            surf.fill_rounded_rect(
                Rect::from_xywh(lane.left + 4, lane.top + 1, lane.width() - 8, 3),
                1,
                stripe_col,
            );

            // Column Header (name + WIP/count + points)
            let hr = layout::col_header_label_rect(ci);
            surf.fill_circle(hr.left + 5, hr.top + 8, 3, stripe_col, hr);
            let title_fit = fit_text_ellipsis(Weight::Bold, 12, col.name(), hr.width() - 14);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                hr.left + 12,
                hr.top,
                &title_fit,
                c(p.text),
                hr,
            );

            let meta_txt = if col == Column::InProgress {
                format!(
                    "{}/{} WIP{} · {}p",
                    m.col_cards[ci],
                    m.wip_limit,
                    if is_wip_warn { "!" } else { "" },
                    m.col_points[ci]
                )
            } else {
                format!("{} cards · {}p", m.col_cards[ci], m.col_points[ci])
            };
            let meta_ink = if is_wip_warn {
                Color::rgb(251, 113, 133)
            } else {
                c(p.muted)
            };
            let meta_fit = fit_text_ellipsis(Weight::Regular, 12, &meta_txt, hr.width() - 2);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                hr.left + 2,
                hr.top + 13,
                &meta_fit,
                meta_ink,
                hr,
            );

            // Column quick-add `+` button
            self.draw_pill(
                surf,
                layout::col_add_rect(ci),
                "+",
                false,
                true,
                self.hover == Some(UiTarget::ColAdd(ci)),
                None,
                p,
            );

            // Visible Cards (up to 4 slots)
            let all_filtered = self.doc.filtered_ids_in_col(col);
            let vis_ids = self.doc.visible_ids_in_col(col);

            if vis_ids.is_empty() {
                let empty_r = Rect::from_xywh(lane.left + 8, 200, lane.width() - 16, 36);
                surf.draw_rounded_outline(empty_r, 5, c(p.line));
                let em = fit_text_ellipsis(Weight::Regular, 12, "No matching cards", empty_r.width() - 8);
                let etw = fonts::text_width(Weight::Regular, 12, &em);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    empty_r.left + (empty_r.width() - etw) / 2,
                    empty_r.top + (empty_r.height() - FONT_H) / 2,
                    &em,
                    c(p.muted),
                    empty_r,
                );
            } else {
                for (slot, &cid) in vis_ids.iter().take(MAX_VISIBLE_PER_COL).enumerate() {
                    if let Some(card) = self.doc.card_by_id(cid) {
                        self.draw_card(
                            surf,
                            layout::card_rect(ci, slot),
                            card,
                            self.doc.selected_card_id == Some(card.id),
                            self.hover == Some(UiTarget::CardSlot(ci, slot)),
                            p,
                        );
                    }
                }
            }

            // Column Footer Scroll Controls
            let can_up = self.doc.col_scroll[ci] > 0;
            let can_dn = self.doc.col_scroll[ci] + MAX_VISIBLE_PER_COL < all_filtered.len();
            self.draw_pill(
                surf,
                layout::col_scroll_up_rect(ci),
                "Up",
                false,
                can_up,
                self.hover == Some(UiTarget::ColScrollUp(ci)),
                None,
                p,
            );
            self.draw_pill(
                surf,
                layout::col_scroll_dn_rect(ci),
                "Dn",
                false,
                can_dn,
                self.hover == Some(UiTarget::ColScrollDown(ci)),
                None,
                p,
            );

            let pr = layout::col_page_label_rect(ci);
            let range_txt = if all_filtered.is_empty() {
                String::from("0/0")
            } else {
                let first = self.doc.col_scroll[ci] + 1;
                let last = (self.doc.col_scroll[ci] + vis_ids.len()).min(all_filtered.len());
                format!("{first}-{last}/{}", all_filtered.len())
            };
            let rfit = fit_text_ellipsis(Weight::Regular, 12, &range_txt, pr.width());
            let rtw = fonts::text_width(Weight::Regular, 12, &rfit);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                pr.left + (pr.width() - rtw) / 2,
                pr.top + (pr.height() - FONT_H) / 2,
                &rfit,
                c(p.muted),
                pr,
            );
        }
    }

    fn draw_card(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        card: &Card,
        selected: bool,
        hovered: bool,
        p: &gui_core::appearance::Palette,
    ) {
        let pri_col = c(card.priority.color_rgb());
        let tag_col = c(card.tag.color_rgb());

        let bg = if selected {
            mix_rgb(c(p.raised), c(p.accent), 38)
        } else if hovered {
            c(p.raised)
        } else {
            mix_rgb(c(p.inset), c(p.raised), 120)
        };
        let border = if selected {
            c(p.accent)
        } else if hovered {
            mix_rgb(c(p.line), c(p.accent), 128)
        } else {
            c(p.line)
        };

        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);

        // Left priority stripe (3px)
        surf.fill_rounded_rect(
            Rect::from_xywh(rect.left + 1, rect.top + 4, 3, rect.height() - 8),
            1,
            pri_col,
        );

        // Row 1: Issue Key (left) + Priority badge + Story Points badge (right)
        let key_clip = Rect::from_xywh(rect.left + 8, rect.top + 4, 58, 16);
        let key_fit = fit_text_ellipsis(Weight::Bold, 12, &card.key, key_clip.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            key_clip.left,
            key_clip.top,
            &key_fit,
            c(p.muted),
            key_clip,
        );

        let pri_badge = Rect::from_xywh(rect.right - 56, rect.top + 5, 24, 15);
        surf.fill_rounded_rect(pri_badge, 3, mix_rgb(c(p.inset), pri_col, 95));
        let pc = card.priority.code();
        let pcw = fonts::text_width(Weight::Bold, 12, pc);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            pri_badge.left + (pri_badge.width() - pcw) / 2,
            pri_badge.top,
            pc,
            Color::rgb(255, 255, 255),
            pri_badge,
        );

        let pts_badge = Rect::from_xywh(rect.right - 29, rect.top + 5, 24, 15);
        surf.fill_rounded_rect(pts_badge, 3, c(p.inset));
        surf.draw_rounded_outline(pts_badge, 3, c(p.line));
        let pts_s = format!("{}p", card.points);
        let psw = fonts::text_width(Weight::Bold, 12, &pts_s);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            pts_badge.left + (pts_badge.width() - psw) / 2,
            pts_badge.top,
            &pts_s,
            c(p.text),
            pts_badge,
        );

        // Row 2-3: Wrapped Title (max 2 lines, strictly measured)
        let title_w = rect.width() - 14;
        let title_lines = wrap_text_measured(Weight::Regular, 12, &card.title, title_w, 2);
        let title_clip = Rect::from_xywh(rect.left + 8, rect.top + 22, title_w, 34);
        for (li, line) in title_lines.iter().enumerate() {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                rect.left + 8,
                rect.top + 23 + (li as i32) * 16,
                line,
                c(p.text),
                title_clip,
            );
        }

        // Row 4: Tag Pill (left) + Initials badge + Subtask progress pill (right)
        let tag_r = Rect::from_xywh(rect.left + 8, rect.bottom - 21, 58, 16);
        surf.fill_rounded_rect(tag_r, 3, mix_rgb(c(p.inset), tag_col, 72));
        surf.draw_rounded_outline(tag_r, 3, mix_rgb(c(p.line), tag_col, 140));
        let tag_fit = fit_text_ellipsis(Weight::Regular, 12, card.tag.name(), tag_r.width() - 6);
        let ttw = fonts::text_width(Weight::Regular, 12, &tag_fit);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            tag_r.left + (tag_r.width() - ttw) / 2,
            tag_r.top,
            &tag_fit,
            Color::rgb(248, 250, 252),
            tag_r,
        );

        // Assignee initials badge
        let av_r = Rect::from_xywh(rect.right - 64, rect.bottom - 21, 24, 16);
        surf.fill_rounded_rect(av_r, 8, c(p.bar));
        surf.draw_rounded_outline(av_r, 8, c(p.line));
        let init = fit_text_ellipsis(Weight::Bold, 12, &card.initials(), av_r.width() - 4);
        let itw = fonts::text_width(Weight::Bold, 12, &init);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            av_r.left + (av_r.width() - itw) / 2,
            av_r.top,
            &init,
            c(p.accent),
            av_r,
        );

        // Subtask count pill
        let done = card.subtasks_done();
        let st_r = Rect::from_xywh(rect.right - 37, rect.bottom - 21, 32, 16);
        let all_done = done == SUBTASK_COUNT;
        let st_bg = if all_done {
            mix_rgb(c(p.inset), Color::rgb(16, 185, 129), 80)
        } else {
            c(p.inset)
        };
        let st_bd = if all_done {
            Color::rgb(52, 211, 153)
        } else {
            c(p.line)
        };
        surf.fill_rounded_rect(st_r, 3, st_bg);
        surf.draw_rounded_outline(st_r, 3, st_bd);
        let st_txt = format!("{done}/{SUBTASK_COUNT}");
        let stw = fonts::text_width(Weight::Bold, 12, &st_txt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            12,
            st_r.left + (st_r.width() - stw) / 2,
            st_r.top,
            &st_txt,
            if all_done { Color::rgb(209, 250, 229) } else { c(p.muted) },
            st_r,
        );
    }

    fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(INSPECTOR_RECT, c(p.surface));
        surf.fill_rect(
            Rect::new(INSPECTOR_RECT.left, INSPECTOR_RECT.top, INSPECTOR_RECT.left + 1, INSPECTOR_RECT.bottom),
            c(p.line),
        );

        let sel = self.doc.selected_card();
        let has_sel = sel.is_some();

        // Inspector Header (y = 132..154)
        let hdr_r = Rect::from_xywh(620, 132, 186, 20);
        let hdr_txt = match sel {
            Some(card) => format!("{}  ·  {}", card.key, card.column.name()),
            None => String::from("Card Inspector (None)"),
        };
        let hdr_fit = fit_text_ellipsis(Weight::Bold, 14, &hdr_txt, hdr_r.width());
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            14,
            hdr_r.left,
            hdr_r.top + 2,
            &hdr_fit,
            c(p.text),
            hdr_r,
        );

        if let Some(card) = sel {
            let pct_r = Rect::from_xywh(810, 133, 60, 18);
            let done = card.subtasks_done();
            let pct = card.subtask_pct();
            let pill_col = if done == SUBTASK_COUNT {
                Color::rgb(16, 185, 129)
            } else {
                Color::rgb(99, 102, 241)
            };
            surf.fill_rounded_rect(pct_r, 4, mix_rgb(c(p.inset), pill_col, 85));
            surf.draw_rounded_outline(pct_r, 4, pill_col);
            let pl = format!("{done}/{SUBTASK_COUNT} {pct}%");
            let pfit = fit_text_ellipsis(Weight::Bold, 12, &pl, pct_r.width() - 6);
            let ptw = fonts::text_width(Weight::Bold, 12, &pfit);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                pct_r.left + (pct_r.width() - ptw) / 2,
                pct_r.top + 1,
                &pfit,
                Color::rgb(248, 250, 252),
                pct_r,
            );
        }

        // Action strip
        let can_left = sel.map(|c| c.column.prev().is_some()).unwrap_or(false);
        let can_right = sel.map(|c| c.column.next().is_some()).unwrap_or(false);
        self.draw_pill(surf, layout::move_left_rect(), "<<", false, can_left, self.hover == Some(UiTarget::MoveLeft), None, p);
        self.draw_pill(surf, layout::move_right_rect(), ">>", false, can_right, self.hover == Some(UiTarget::MoveRight), None, p);
        self.draw_pill(surf, layout::move_up_rect(), "Up", false, has_sel, self.hover == Some(UiTarget::MoveUp), None, p);
        self.draw_pill(surf, layout::move_down_rect(), "Dn", false, has_sel, self.hover == Some(UiTarget::MoveDown), None, p);
        self.draw_pill(surf, layout::dup_card_rect(), "Dup", false, has_sel, self.hover == Some(UiTarget::DupCard), None, p);
        self.draw_pill(
            surf,
            layout::del_card_rect(),
            "Del",
            false,
            has_sel,
            self.hover == Some(UiTarget::DelCard),
            Some(c(p.danger)),
            p,
        );

        let draw_section_lbl = |surf: &mut SurfaceMut<'_>, x: i32, y: i32, w: i32, lbl: &str| {
            let r = Rect::from_xywh(x, y, w, 14);
            let fitted = fit_text_ellipsis(Weight::Bold, 12, lbl, w);
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, x, y, &fitted, c(p.muted), r);
        };

        // Title
        draw_section_lbl(surf, 620, 186, 120, "Title");
        self.draw_textbox_single(
            surf,
            layout::insp_title_rect(),
            sel.map(|c| c.title.as_str()).unwrap_or(""),
            "Card title...",
            self.doc.focus == FocusField::Title,
            p,
        );

        // Assignee & Due Date
        draw_section_lbl(surf, 620, 227, 120, "Assignee");
        draw_section_lbl(surf, 747, 227, 120, "Due Date");
        self.draw_textbox_single(
            surf,
            layout::insp_assignee_rect(),
            sel.map(|c| c.assignee.as_str()).unwrap_or(""),
            "Assignee...",
            self.doc.focus == FocusField::Assignee,
            p,
        );
        self.draw_textbox_single(
            surf,
            layout::insp_due_rect(),
            sel.map(|c| c.due_date.as_str()).unwrap_or(""),
            "YYYY-MM-DD",
            self.doc.focus == FocusField::DueDate,
            p,
        );

        // Priority selector
        draw_section_lbl(surf, 620, 268, 120, "Priority");
        for (i, &pri) in Priority::ALL.iter().enumerate() {
            let active = sel.map(|c| c.priority == pri).unwrap_or(false);
            self.draw_pill(
                surf,
                layout::insp_priority_rect(i),
                pri.short_label(),
                active,
                has_sel,
                self.hover == Some(UiTarget::InspPriority(i)),
                Some(c(pri.color_rgb())),
                p,
            );
        }

        // Tag selector
        draw_section_lbl(surf, 620, 307, 120, "Tag");
        for (i, &tag) in Tag::ALL.iter().enumerate() {
            let active = sel.map(|c| c.tag == tag).unwrap_or(false);
            self.draw_pill(
                surf,
                layout::insp_tag_rect(i),
                tag.name(),
                active,
                has_sel,
                self.hover == Some(UiTarget::InspTag(i)),
                Some(c(tag.color_rgb())),
                p,
            );
        }

        // Story Points selector
        draw_section_lbl(surf, 620, 346, 140, "Story Points");
        for (i, &pts) in STORY_POINTS.iter().enumerate() {
            let active = sel.map(|c| c.points == pts).unwrap_or(false);
            let lbl = format!("{pts} pt");
            self.draw_pill(
                surf,
                layout::insp_points_rect(i),
                &lbl,
                active,
                has_sel,
                self.hover == Some(UiTarget::InspPoints(i)),
                None,
                p,
            );
        }

        // Description / Notes (wrapped 2-line box)
        draw_section_lbl(surf, 620, 385, 180, "Description / Notes");
        let dr = layout::insp_desc_rect();
        let desc_focused = self.doc.focus == FocusField::Description;
        surf.fill_rounded_rect(dr, 4, c(p.inset));
        surf.draw_rounded_outline(dr, 4, if desc_focused { c(p.accent) } else { c(p.line) });
        let raw_desc = sel.map(|c| c.description.as_str()).unwrap_or("");
        let shown_desc = if desc_focused {
            format!("{}|", self.ime.shown(raw_desc))
        } else {
            String::from(raw_desc)
        };
        if shown_desc.is_empty() && !desc_focused {
            let ph = fit_text_ellipsis(Weight::Regular, 12, "Click to add notes...", dr.width() - 10);
            fonts::draw_text(surf, &self.font, Weight::Regular, 12, dr.left + 5, dr.top + 4, &ph, c(p.muted), dr);
        } else {
            let wrapped = wrap_text_measured(Weight::Regular, 12, &shown_desc, dr.width() - 10, 3);
            for (li, line) in wrapped.iter().enumerate() {
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    12,
                    dr.left + 5,
                    dr.top + 3 + (li as i32) * 14,
                    line,
                    c(p.text),
                    dr,
                );
            }
        }

        // Subtasks Checklist + Progress Pill
        draw_section_lbl(surf, 620, 453, 120, "Subtasks Checklist");
        if let Some(card) = sel {
            let done = card.subtasks_done();
            let prog_bg = Rect::from_xywh(742, 456, 128, 8);
            surf.fill_rounded_rect(prog_bg, 4, c(p.inset));
            surf.draw_rounded_outline(prog_bg, 4, c(p.line));
            let fw = (prog_bg.width() * done as i32) / (SUBTASK_COUNT as i32);
            if fw > 0 {
                surf.fill_rounded_rect(
                    Rect::from_xywh(prog_bg.left, prog_bg.top, fw.max(4), prog_bg.height()),
                    4,
                    Color::rgb(52, 211, 153),
                );
            }
        }

        for i in 0..SUBTASK_COUNT {
            let sr = layout::insp_subtask_rect(i);
            let hovered = self.hover == Some(UiTarget::InspSubtask(i));
            let (title, checked) = match sel {
                Some(c) => (c.subtasks[i].title.as_str(), c.subtasks[i].done),
                None => ("-", false),
            };
            let bg = if hovered && has_sel {
                c(p.raised)
            } else {
                c(p.inset)
            };
            let bd = if checked {
                Color::rgb(52, 211, 153)
            } else if hovered && has_sel {
                c(p.accent)
            } else {
                c(p.line)
            };
            surf.fill_rounded_rect(sr, 4, bg);
            surf.draw_rounded_outline(sr, 4, bd);

            // Checkbox square
            let cb = Rect::from_xywh(sr.left + 6, sr.top + 4, 15, 15);
            if checked {
                surf.fill_rounded_rect(cb, 3, Color::rgb(16, 185, 129));
                let chk = "v";
                let cw = fonts::text_width(Weight::Bold, 12, chk);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    12,
                    cb.left + (cb.width() - cw) / 2,
                    cb.top,
                    chk,
                    Color::rgb(255, 255, 255),
                    cb,
                );
            } else {
                surf.fill_rounded_rect(cb, 3, c(p.surface));
                surf.draw_rounded_outline(cb, 3, c(p.muted));
            }

            let text_clip = Rect::from_xywh(sr.left + 26, sr.top, sr.width() - 32, sr.height());
            let fitted = fit_text_ellipsis(Weight::Regular, 12, title, text_clip.width());
            let ink = if checked { c(p.muted) } else { c(p.text) };
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                text_clip.left,
                sr.top + (sr.height() - FONT_H) / 2,
                &fitted,
                ink,
                text_clip,
            );
        }
    }

    fn draw_status_bar(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        m: &SprintMetrics,
    ) {
        surf.fill_rect(STATUS_RECT, c(p.bar));
        surf.fill_rect(
            Rect::new(STATUS_RECT.left, STATUS_RECT.top, STATUS_RECT.right, STATUS_RECT.top + 1),
            c(p.line),
        );
        let sel_key = self
            .doc
            .selected_card()
            .map(|c| c.key.as_str())
            .unwrap_or("--");
        let line = format!(
            "{sel_key}  |  Done {}/{} pts ({}%)  |  WIP {}/{}  |  [/] Move  Ctrl+N Add  Ctrl+Z/Y  |  {}",
            m.done_points, m.total_points, m.completion_pct, m.in_progress_count, m.wip_limit, self.doc.status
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
        "KanbanFlow",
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
                    let ts_ms = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.doc);
                    let mut log = core::mem::replace(
                        &mut app.doc.sem_log,
                        SemanticLogger::new("kanbanflow"),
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
                        for ci in 0..COLUMN_COUNT {
                            if layout::col_panel_rect(ci).contains_point(p.x, p.y) {
                                let delta = if p.wheel > 0 { -1 } else { 1 };
                                let col = Column::from_index(ci);
                                app.doc.scroll_column(col, delta);
                                app.doc.sem_log.log_human(
                                    now_ms(),
                                    NID_COL_SCROLL_AREA_BASE + ci as u32,
                                    "wheel.scroll",
                                    col.name(),
                                    &format!("offset={}", app.doc.col_scroll[ci]),
                                );
                                redraw = true;
                                user_interaction = true;
                                break;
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
