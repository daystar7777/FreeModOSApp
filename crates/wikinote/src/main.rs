//! WikiNote — Native FreeModOS `uitk` local Markdown personal wiki.
//! Manages linked `.md` notes under `/home/.appdata/wikinote`, `[[wikilinks]]`,
//! backlinks, `#tags`, live rendered preview, and interactive link graph analytics.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod layout;
mod semantic;
#[cfg(target_os = "none")]
mod storage;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String, vec::Vec};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, SemanticOutcome};
    use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
    use uitk::{clipboard, fonts, key_char, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
        MOD_ALT, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
        POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT,
        VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    fn now_ms() -> u64 {
        userlib::syscall::clock_ns() / 1_000_000
    }

    use crate::{
        engine::{
            clamp_char_boundary, extract_outline, parse_inline_spans, parse_markdown_blocks,
            starter_notes, wrap_editor_lines, FocusArea, InlineSpan, MdBlock, VaultEngine,
            VisualEditorRow,
        },
        layout::{
            self, HitTarget, QuickInsert, ViewMode, EDITOR_GUTTER_W, EDITOR_LINE_H,
            INSPECTOR_VISIBLE_BACKLINKS, INSPECTOR_VISIBLE_OUTGOING, INSPECTOR_VISIBLE_OUTLINE,
            SIDEBAR_VISIBLE_NOTES, SIDEBAR_VISIBLE_TAGS, WIN_H, WIN_W, WIN_X, WIN_Y,
        },
        semantic::{self, SemanticEffect},
        storage,
    };

    // High-contrast Obsidian-inspired violet & midnight-slate dark-glass palette.
    const BG_BASE: Color = Color::rgb(13, 16, 28);
    const BG_TOOLBAR: Color = Color::rgb(20, 25, 42);
    const BG_PANEL: Color = Color::rgb(17, 22, 37);
    const BG_CARD: Color = Color::rgb(26, 33, 54);
    const BG_HOVER: Color = Color::rgb(36, 45, 74);
    const BG_INPUT: Color = Color::rgb(10, 13, 23);
    const BG_CODE: Color = Color::rgb(11, 15, 27);
    const BG_STATUS: Color = Color::rgb(14, 18, 31);
    const BG_LINE_HL: Color = Color::rgb(25, 31, 52);

    const BORDER_SUBTLE: Color = Color::rgb(40, 50, 78);
    const BORDER_BRIGHT: Color = Color::rgb(82, 98, 142);
    const DIVIDER: Color = Color::rgb(34, 42, 68);

    const TEXT_MAIN: Color = Color::rgb(242, 246, 254);
    const TEXT_BODY: Color = Color::rgb(214, 224, 242);
    const TEXT_SUB: Color = Color::rgb(154, 169, 200);
    const TEXT_DIM: Color = Color::rgb(98, 114, 148);

    const VIOLET_PRIMARY: Color = Color::rgb(109, 40, 217);
    const VIOLET_HOVER: Color = Color::rgb(124, 58, 237);
    const VIOLET_BG: Color = Color::rgb(44, 28, 86);
    const LAVENDER: Color = Color::rgb(196, 181, 253);
    const LAVENDER_BRIGHT: Color = Color::rgb(224, 216, 255);

    const CYAN: Color = Color::rgb(56, 189, 248);
    const CYAN_BG: Color = Color::rgb(18, 48, 72);

    const EMERALD: Color = Color::rgb(52, 211, 153);
    const EMERALD_BG: Color = Color::rgb(16, 54, 46);

    const AMBER: Color = Color::rgb(251, 191, 36);
    const AMBER_BG: Color = Color::rgb(64, 44, 16);

    const ROSE: Color = Color::rgb(251, 113, 133);
    const ROSE_BG: Color = Color::rgb(68, 20, 38);

    #[derive(Debug, Clone)]
    enum PreviewHit {
        WikiLink { rect: Rect, target: String },
        Tag { rect: Rect, tag: String },
        Checkbox { rect: Rect, line_idx: usize },
    }

    impl PreviewHit {
        fn rect(&self) -> Rect {
            match self {
                Self::WikiLink { rect, .. }
                | Self::Tag { rect, .. }
                | Self::Checkbox { rect, .. } => *rect,
            }
        }
    }

    struct WikiNoteApp {
        eng: VaultEngine,
        hover: Option<HitTarget>,
        hover_preview_hit: Option<usize>,
        hover_graph_node: Option<usize>,
        drag_window: Option<(i32, i32)>,
        preview_hits: Vec<PreviewHit>,
        editor_rows: Vec<VisualEditorRow>,
        preview_content_h: i32,
    }

    impl WikiNoteApp {
        fn new() -> Self {
            let ts = now_ms();
            let mut disk_notes = storage::load_vault_notes();
            let seeded = disk_notes.is_empty();
            if seeded {
                disk_notes = starter_notes();
                let written = storage::seed_notes_to_disk(&disk_notes);
                let mut eng = VaultEngine::from_notes(disk_notes, Some("welcome"));
                if written > 0 {
                    eng.set_status(
                        format!("Initialized {written} starter notes in /home/.appdata/wikinote"),
                        true,
                    );
                    eng.sem_log.log_file(
                        ts,
                        LogActor::App,
                        "vault.seed",
                        storage::VAULT_DIR,
                        &format!("{written} starter notes"),
                    );
                } else {
                    eng.set_status("Loaded 7 starter notes (in-memory vault)", true);
                    eng.sem_log.log_error(
                        ts,
                        0,
                        "vault.seed",
                        storage::VAULT_DIR,
                        "in-memory fallback (disk unavailable)",
                    );
                }
                let _ = storage::save_config(&eng.serialize_config());
                return Self::wrap(eng);
            }
            let mut eng = VaultEngine::from_notes(disk_notes, Some("welcome"));
            if let Some(cfg) = storage::load_config() {
                eng.apply_config(&cfg);
            }
            let count = eng.notes.len();
            eng.set_status(
                format!("Loaded {count} notes from /home/.appdata/wikinote"),
                true,
            );
            eng.sem_log.log_file(
                ts,
                LogActor::App,
                "vault.load",
                storage::VAULT_DIR,
                &format!("{count} notes"),
            );
            Self::wrap(eng)
        }

        fn wrap(eng: VaultEngine) -> Self {
            Self {
                eng,
                hover: None,
                hover_preview_hit: None,
                hover_graph_node: None,
                drag_window: None,
                preview_hits: Vec::new(),
                editor_rows: Vec::new(),
                preview_content_h: 0,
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
                "wikinote",
                reason,
            );
            let _ = self.eng.sem_log.flush_to_os(client, wid);
        }

        fn save_active_to_disk(&mut self, actor: LogActor) {
            let ts = now_ms();
            if self.eng.focus == FocusArea::Title {
                if let Some((old_slug, new_slug)) = self.eng.commit_title_rename() {
                    storage::rename_note_file(&old_slug, &new_slug);
                    self.eng.sem_log.log_file(
                        ts,
                        actor,
                        "note.rename",
                        &storage::note_path(&new_slug),
                        &format!("from {old_slug}"),
                    );
                }
            }
            let ok = storage::save_note(self.eng.active_note());
            let _ = storage::save_config(&self.eng.serialize_config());
            let fname = self.eng.active_note().filename();
            let path = format!("{}/{fname}", storage::VAULT_DIR);
            if ok {
                let bytes = self.eng.active_note().body.len();
                self.eng.active_note_mut().dirty = false;
                self.eng
                    .set_status(format!("Saved /home/.appdata/wikinote/{fname}"), true);
                self.eng
                    .sem_log
                    .log_file(ts, actor, "note.save", &path, &format!("{bytes} B"));
            } else {
                self.eng.set_status("Save failed (disk unavailable)", false);
                self.eng.sem_log.log_error(
                    ts,
                    semantic::NODE_BTN_SAVE_NOTE,
                    "note.save",
                    &path,
                    "disk unavailable",
                );
            }
        }

        fn persist_all_dirty(&mut self) {
            let ts = now_ms();
            let mut saved = 0usize;
            let mut failed = 0usize;
            for note in &mut self.eng.notes {
                if note.dirty {
                    if storage::save_note(note) {
                        note.dirty = false;
                        saved += 1;
                    } else {
                        failed += 1;
                    }
                }
            }
            let _ = storage::save_config(&self.eng.serialize_config());
            if saved > 0 {
                self.eng.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "vault.save_dirty",
                    storage::VAULT_DIR,
                    &format!("{saved} notes"),
                );
            }
            if failed > 0 {
                self.eng.sem_log.log_error(
                    ts,
                    0,
                    "vault.save_dirty",
                    storage::VAULT_DIR,
                    &format!("{failed} notes failed"),
                );
            }
        }

        fn apply_semantic_effect(&mut self, effect: SemanticEffect) {
            let ts = now_ms();
            match effect {
                SemanticEffect::None => {}
                SemanticEffect::SyncScroll => {
                    self.sync_cursor_scroll();
                }
                SemanticEffect::SaveConfig => {
                    let _ = storage::save_config(&self.eng.serialize_config());
                }
                SemanticEffect::SaveActiveAndConfig => {
                    let path = storage::note_path(&self.eng.active_note().slug);
                    let bytes = self.eng.active_note().body.len();
                    if storage::save_note(self.eng.active_note()) {
                        self.eng.active_note_mut().dirty = false;
                        self.eng.sem_log.log_file(
                            ts,
                            LogActor::Agent,
                            "note.save",
                            &path,
                            &format!("{bytes} B"),
                        );
                    } else {
                        self.eng.sem_log.log_error(
                            ts,
                            semantic::NODE_BTN_SAVE_NOTE,
                            "note.save",
                            &path,
                            "write failed",
                        );
                    }
                    let _ = storage::save_config(&self.eng.serialize_config());
                    self.sync_cursor_scroll();
                }
                SemanticEffect::SaveActiveNow => {
                    self.save_active_to_disk(LogActor::Agent);
                }
                SemanticEffect::RenameAndSave { old_slug, new_slug } => {
                    storage::rename_note_file(&old_slug, &new_slug);
                    self.eng.sem_log.log_file(
                        ts,
                        LogActor::Agent,
                        "note.rename",
                        &storage::note_path(&new_slug),
                        &format!("from {old_slug}"),
                    );
                    self.save_active_to_disk(LogActor::Agent);
                }
                SemanticEffect::DeleteFile { slug } => {
                    let path = storage::note_path(&slug);
                    storage::delete_note_file(&slug);
                    let _ = storage::save_config(&self.eng.serialize_config());
                    self.eng
                        .sem_log
                        .log_file(ts, LogActor::Agent, "note.delete", &path, "deleted");
                }
                SemanticEffect::ExportMarkdown { path, content } => {
                    match storage::write_file_all(&path, content.as_bytes()) {
                        Ok(()) => {
                            self.eng.set_status(
                                format!("Exported Markdown ({} B) -> {path}", content.len()),
                                true,
                            );
                            self.eng.sem_log.log_file(
                                ts,
                                LogActor::Agent,
                                "export.md",
                                &path,
                                &format!("{} B", content.len()),
                            );
                        }
                        Err(_) => {
                            self.eng
                                .set_status(format!("Markdown export failed -> {path}"), false);
                            self.eng.sem_log.log_error(
                                ts,
                                semantic::NID_APP_CTL,
                                "export.md",
                                &path,
                                "write failed",
                            );
                        }
                    }
                }
            }
        }

        fn cycle_focus(&mut self, reverse: bool) {
            // Commit pending title rename when leaving Title
            if self.eng.focus == FocusArea::Title {
                if let Some((old_slug, new_slug)) = self.eng.commit_title_rename() {
                    storage::rename_note_file(&old_slug, &new_slug);
                    let _ = storage::save_note(self.eng.active_note());
                    let _ = storage::save_config(&self.eng.serialize_config());
                }
            }
            let next = match self.eng.view_mode {
                ViewMode::Graph => match self.eng.focus {
                    FocusArea::Search => FocusArea::None,
                    _ => FocusArea::Search,
                },
                ViewMode::Preview => match self.eng.focus {
                    FocusArea::Search => {
                        if reverse { FocusArea::None } else { FocusArea::Title }
                    }
                    FocusArea::Title => {
                        if reverse { FocusArea::Search } else { FocusArea::None }
                    }
                    _ => {
                        if reverse { FocusArea::Title } else { FocusArea::Search }
                    }
                },
                ViewMode::Split | ViewMode::Edit => match self.eng.focus {
                    FocusArea::Search => {
                        if reverse { FocusArea::Editor } else { FocusArea::Title }
                    }
                    FocusArea::Title => {
                        if reverse { FocusArea::Search } else { FocusArea::Editor }
                    }
                    FocusArea::Editor => {
                        if reverse { FocusArea::Title } else { FocusArea::Search }
                    }
                    FocusArea::None => FocusArea::Search,
                },
            };
            self.eng.focus = next;
            let label = match next {
                FocusArea::Search => "Focus: Search Notes",
                FocusArea::Title => "Focus: Note Title (Enter to rename, Esc to cancel)",
                FocusArea::Editor => "Focus: Markdown Editor",
                FocusArea::None => "Focus: Workspace",
            };
            self.eng.set_status(label, true);
        }

        fn refresh_editor_rows(&mut self) {
            let text_rect = layout::editor_text_rect(self.eng.view_mode);
            if text_rect.is_empty() {
                self.editor_rows.clear();
                return;
            }
            let max_w = (text_rect.width() - EDITOR_GUTTER_W - 10).max(48);
            self.editor_rows = wrap_editor_lines(&self.eng.active_note().body, max_w, |s| {
                fonts::text_width(fonts::Weight::Regular, 12, s)
            });
            let vis = (text_rect.height() / EDITOR_LINE_H).max(1) as usize;
            let max_scroll = self.editor_rows.len().saturating_sub(vis);
            if self.eng.editor_scroll > max_scroll {
                self.eng.editor_scroll = max_scroll;
            }
        }

        fn sync_cursor_scroll(&mut self) {
            self.refresh_editor_rows();
            let text_rect = layout::editor_text_rect(self.eng.view_mode);
            if !text_rect.is_empty() {
                let vis = (text_rect.height() / EDITOR_LINE_H).max(1) as usize;
                self.eng.ensure_cursor_visible(&self.editor_rows, vis);
            }
        }

        fn place_cursor_from_click(&mut self, px: i32, py: i32) {
            self.refresh_editor_rows();
            let text_rect = layout::editor_text_rect(self.eng.view_mode);
            if text_rect.is_empty() || self.editor_rows.is_empty() {
                return;
            }
            let rel_row = ((py - text_rect.top) / EDITOR_LINE_H).max(0) as usize;
            let row_idx = (self.eng.editor_scroll + rel_row).min(self.editor_rows.len() - 1);
            let row = self.editor_rows[row_idx].clone();
            let body = &self.eng.active_note().body;
            let start = clamp_char_boundary(body, row.byte_start);
            let end = clamp_char_boundary(body, row.byte_end);
            let seg = &body[start..end];
            let target_x = (px - (text_rect.left + EDITOR_GUTTER_W + 4)).max(0);

            let mut best_off = seg.len();
            let mut prev_w = 0i32;
            for (off, ch) in seg.char_indices() {
                let next = off + ch.len_utf8();
                let w = fonts::text_width(fonts::Weight::Regular, 12, &seg[..next]);
                let mid = (prev_w + w) / 2;
                if target_x <= mid {
                    best_off = off;
                    break;
                }
                prev_w = w;
            }
            self.eng.cursor = start + best_off;
        }

        fn handle_hit(&mut self, target: HitTarget, px: i32, py: i32) -> bool {
            let ts = now_ms();
            // Commit pending title rename if user clicks elsewhere
            if target != HitTarget::TitleInput && self.eng.focus == FocusArea::Title {
                if let Some((old_slug, new_slug)) = self.eng.commit_title_rename() {
                    storage::rename_note_file(&old_slug, &new_slug);
                    let _ = storage::save_note(self.eng.active_note());
                    self.eng.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "note.rename",
                        &storage::note_path(&new_slug),
                        &format!("from {old_slug}"),
                    );
                }
            }
            if target != HitTarget::DeleteNote {
                self.eng.delete_armed = false;
            }

            match target {
                HitTarget::NavBack => {
                    let ok = self.eng.nav_back();
                    if ok {
                        let slug = self.eng.active_note().slug.clone();
                        self.eng.sem_log.log_human(ts, semantic::NODE_BTN_NAV_BACK, "ui.nav_back", &slug, "click");
                    }
                    true
                }
                HitTarget::NavForward => {
                    let ok = self.eng.nav_forward();
                    if ok {
                        let slug = self.eng.active_note().slug.clone();
                        self.eng.sem_log.log_human(ts, semantic::NODE_BTN_NAV_FORWARD, "ui.nav_fwd", &slug, "click");
                    }
                    true
                }
                HitTarget::NewNote => {
                    self.eng.create_new_note();
                    let path = storage::note_path(&self.eng.active_note().slug);
                    let slug = self.eng.active_note().slug.clone();
                    let _ = storage::save_note(self.eng.active_note());
                    let _ = storage::save_config(&self.eng.serialize_config());
                    self.eng.sem_log.log_human(ts, semantic::NODE_BTN_NEW_NOTE, "ui.note_new", &slug, "click");
                    self.eng.sem_log.log_file(ts, LogActor::Human, "note.create", &path, "new note");
                    self.sync_cursor_scroll();
                    true
                }
                HitTarget::SaveNote => {
                    self.eng.sem_log.log_human(ts, semantic::NODE_BTN_SAVE_NOTE, "ui.note_save", "Save Note", "click");
                    self.save_active_to_disk(LogActor::Human);
                    true
                }
                HitTarget::PinNote => {
                    self.eng.toggle_pin_active();
                    let _ = storage::save_config(&self.eng.serialize_config());
                    let state = if self.eng.active_note().pinned { "pinned" } else { "unpinned" };
                    let slug = self.eng.active_note().slug.clone();
                    self.eng.sem_log.log_human(ts, semantic::NODE_CHK_PIN_NOTE, "ui.note_pin", &slug, state);
                    true
                }
                HitTarget::DeleteNote => {
                    if let Some(removed_slug) = self.eng.request_delete_active() {
                        let path = storage::note_path(&removed_slug);
                        storage::delete_note_file(&removed_slug);
                        let _ = storage::save_config(&self.eng.serialize_config());
                        self.eng.sem_log.log_human(ts, semantic::NODE_BTN_DELETE_NOTE, "ui.note_delete", &removed_slug, "confirmed");
                        self.eng.sem_log.log_file(ts, LogActor::Human, "note.delete", &path, "deleted");
                    } else if self.eng.delete_armed {
                        let slug = self.eng.active_note().slug.clone();
                        self.eng.sem_log.log_human(ts, semantic::NODE_BTN_DELETE_NOTE, "ui.note_delete", &slug, "armed");
                    }
                    true
                }
                HitTarget::ViewTab(mode) => {
                    self.eng.set_view_mode(mode);
                    let _ = storage::save_config(&self.eng.serialize_config());
                    let nid = match mode {
                        ViewMode::Split => semantic::NODE_TAB_SPLIT,
                        ViewMode::Edit => semantic::NODE_TAB_EDIT,
                        ViewMode::Preview => semantic::NODE_TAB_PREVIEW,
                        ViewMode::Graph => semantic::NODE_TAB_GRAPH,
                    };
                    self.eng.sem_log.log_human(ts, nid, "ui.view", mode.label(), "click");
                    true
                }
                HitTarget::QuickInsert(kind) => {
                    let changed = self.eng.apply_quick_insert(kind);
                    if changed {
                        let nid = match kind {
                            QuickInsert::Heading2 => semantic::NODE_BTN_INS_H2,
                            QuickInsert::Bold => semantic::NODE_BTN_INS_BOLD,
                            QuickInsert::WikiLink => semantic::NODE_BTN_INS_WIKILINK,
                            QuickInsert::Task => semantic::NODE_BTN_INS_TASK,
                            QuickInsert::Tag => semantic::NODE_BTN_INS_TAG,
                        };
                        self.eng.sem_log.log_human(ts, nid, "ui.insert", kind.label(), "click");
                        self.sync_cursor_scroll();
                    }
                    changed
                }
                HitTarget::SearchInput => {
                    self.eng.focus = FocusArea::Search;
                    self.eng.sem_log.log_human(ts, semantic::NODE_INPUT_SEARCH, "ui.focus", "Search Notes", "click");
                    true
                }
                HitTarget::SearchClear => {
                    self.eng.search_query.clear();
                    self.eng.note_list_scroll = 0;
                    self.eng.set_status("Cleared search filter", true);
                    self.eng.sem_log.log_human(ts, semantic::NODE_BTN_SEARCH_CLEAR, "ui.search_clear", "Search", "click");
                    true
                }
                HitTarget::NoteRow(row) => {
                    let filtered = self.eng.filtered_note_indices();
                    let idx = self.eng.note_list_scroll + row;
                    if let Some(&note_idx) = filtered.get(idx) {
                        self.eng.select_note(note_idx, true);
                        let _ = storage::save_config(&self.eng.serialize_config());
                        let slug = self.eng.active_note().slug.clone();
                        self.eng.sem_log.log_human(ts, semantic::NODE_NOTE_ROW_BASE + row as u32, "ui.note_select", &slug, "click");
                        return true;
                    }
                    false
                }
                HitTarget::TagClear => {
                    self.eng.active_tag = None;
                    self.eng.set_status("Showing all tags", true);
                    self.eng.sem_log.log_human(ts, semantic::NODE_BTN_TAG_CLEAR, "ui.tag_clear", "Tags", "click");
                    true
                }
                HitTarget::TagPill(idx) => {
                    let tags = self.eng.all_tags();
                    if let Some(tc) = tags.get(idx) {
                        let t = tc.tag.clone();
                        self.eng.toggle_tag_filter(&t);
                        self.eng.sem_log.log_human(ts, semantic::NODE_TAG_PILL_BASE + idx as u32, "ui.tag_filter", &t, "click");
                        return true;
                    }
                    false
                }
                HitTarget::TitleInput => {
                    self.eng.focus = FocusArea::Title;
                    self.eng
                        .set_status("Editing note title — Enter to rename, Esc to cancel", true);
                    self.eng.sem_log.log_human(ts, semantic::NODE_INPUT_TITLE, "ui.focus", "Note Title", "click");
                    true
                }
                HitTarget::Undo => {
                    let ok = self.eng.undo();
                    if ok {
                        self.eng.sem_log.log_human(ts, semantic::NODE_BTN_UNDO, "ui.undo", "Undo", "click");
                        self.sync_cursor_scroll();
                    }
                    ok
                }
                HitTarget::Redo => {
                    let ok = self.eng.redo();
                    if ok {
                        self.eng.sem_log.log_human(ts, semantic::NODE_BTN_REDO, "ui.redo", "Redo", "click");
                        self.sync_cursor_scroll();
                    }
                    ok
                }
                HitTarget::EditorBody => {
                    self.eng.focus = FocusArea::Editor;
                    self.place_cursor_from_click(px, py);
                    let (ln, col) = self.eng.cursor_line_col();
                    self.eng.sem_log.log_human(ts, semantic::NODE_DOC_EDITOR, "ui.focus", "Markdown Editor", &format!("Ln {ln} Col {col}"));
                    true
                }
                HitTarget::PreviewBody => {
                    // Check interactive preview elements: wikilinks, tags, checkboxes!
                    let hit_clone = self
                        .preview_hits
                        .iter()
                        .find(|h| h.rect().contains_point(px, py))
                        .cloned();
                    if let Some(ph) = hit_clone {
                        match ph {
                            PreviewHit::WikiLink { target, .. } => {
                                let created = self.eng.open_or_create_wikilink(&target).is_some();
                                if created {
                                    let path = storage::note_path(&self.eng.active_note().slug);
                                    let _ = storage::save_note(self.eng.active_note());
                                    self.eng.sem_log.log_file(ts, LogActor::Human, "note.create_stub", &path, &target);
                                }
                                let _ = storage::save_config(&self.eng.serialize_config());
                                self.eng.sem_log.log_human(ts, semantic::NODE_PANEL_PREVIEW, "ui.link_open", &target, if created { "created" } else { "opened" });
                                return true;
                            }
                            PreviewHit::Tag { tag, .. } => {
                                self.eng.toggle_tag_filter(&tag);
                                self.eng.sem_log.log_human(ts, semantic::NODE_PANEL_PREVIEW, "ui.tag_filter", &tag, "preview");
                                return true;
                            }
                            PreviewHit::Checkbox { line_idx, .. } => {
                                if self.eng.toggle_checkbox_at_line(line_idx) {
                                    let _ = storage::save_note(self.eng.active_note());
                                    self.eng.sem_log.log_human(ts, semantic::NODE_PANEL_PREVIEW, "ui.task_toggle", "Preview", &format!("line={}", line_idx + 1));
                                    return true;
                                }
                            }
                        }
                    }
                    false
                }
                HitTarget::GraphCanvas => {
                    let canvas = layout::graph_canvas_rect();
                    if let Some(node) = self.eng.hit_test_graph_node(canvas, px, py) {
                        if let Some(nidx) = node.note_idx {
                            if nidx == self.eng.active_idx {
                                self.eng.set_view_mode(ViewMode::Split);
                                self.eng.sem_log.log_human(ts, semantic::NODE_GRAPH_CANVAS, "ui.graph_open", &node.label, "open");
                            } else {
                                self.eng.select_note(nidx, true);
                                self.eng.set_status(
                                    format!(
                                        "Selected '{}' ({} links) — click again or Open Note",
                                        self.eng.active_note().title,
                                        node.degree
                                    ),
                                    true,
                                );
                                self.eng.sem_log.log_human(ts, semantic::NODE_GRAPH_CANVAS, "ui.graph_select", &node.label, "select");
                            }
                        } else {
                            // Clicking an unresolved stub creates & opens it!
                            if self.eng.open_or_create_wikilink(&node.label).is_some() {
                                let path = storage::note_path(&self.eng.active_note().slug);
                                let _ = storage::save_note(self.eng.active_note());
                                self.eng.sem_log.log_file(ts, LogActor::Human, "note.create_stub", &path, &node.label);
                            }
                            self.eng.sem_log.log_human(ts, semantic::NODE_GRAPH_CANVAS, "ui.graph_stub", &node.label, "create");
                        }
                        let _ = storage::save_config(&self.eng.serialize_config());
                        return true;
                    }
                    false
                }
                HitTarget::GraphOpenSelected => {
                    self.eng.set_view_mode(ViewMode::Split);
                    let _ = storage::save_config(&self.eng.serialize_config());
                    let slug = self.eng.active_note().slug.clone();
                    self.eng.sem_log.log_human(ts, semantic::NODE_BTN_GRAPH_OPEN, "ui.graph_open", &slug, "click");
                    true
                }
                HitTarget::BacklinkRow(row) => {
                    let bl = self.eng.backlinks_for(self.eng.active_idx);
                    if let Some(b) = bl.get(row) {
                        self.eng.select_note(b.source_idx, true);
                        let _ = storage::save_config(&self.eng.serialize_config());
                        let slug = self.eng.active_note().slug.clone();
                        self.eng.sem_log.log_human(ts, semantic::NODE_BACKLINK_ROW_BASE + row as u32, "ui.backlink", &slug, "click");
                        return true;
                    }
                    false
                }
                HitTarget::OutgoingRow(row) => {
                    let out = self.eng.outgoing_links_for(self.eng.active_idx);
                    if let Some(link) = out.get(row) {
                        let target = link.target.clone();
                        let created = self.eng.open_or_create_wikilink(&target).is_some();
                        if created {
                            let path = storage::note_path(&self.eng.active_note().slug);
                            let _ = storage::save_note(self.eng.active_note());
                            self.eng.sem_log.log_file(ts, LogActor::Human, "note.create_stub", &path, &target);
                        }
                        let _ = storage::save_config(&self.eng.serialize_config());
                        self.eng.sem_log.log_human(ts, semantic::NODE_OUTGOING_ROW_BASE + row as u32, "ui.link_open", &target, "click");
                        return true;
                    }
                    false
                }
                HitTarget::OutlineRow(row) => {
                    let outline = extract_outline(&self.eng.active_note().body);
                    if let Some(item) = outline.get(row) {
                        self.eng.jump_to_line(item.line_idx);
                        self.eng.set_status(format!("Jumped to '{}'", item.text), true);
                        self.eng.sem_log.log_human(ts, semantic::NODE_OUTLINE_ROW_BASE + row as u32, "ui.outline_jump", &item.text, &format!("line={}", item.line_idx + 1));
                        return true;
                    }
                    false
                }
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ts = now_ms();
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if alt {
                match vk {
                    0x31 => {
                        self.eng.set_view_mode(ViewMode::Split);
                        self.eng.sem_log.log_human(ts, semantic::NODE_TAB_SPLIT, "ui.key_view", "Split", "Alt+1");
                        return true;
                    }
                    0x32 => {
                        self.eng.set_view_mode(ViewMode::Edit);
                        self.eng.sem_log.log_human(ts, semantic::NODE_TAB_EDIT, "ui.key_view", "Edit", "Alt+2");
                        return true;
                    }
                    0x33 => {
                        self.eng.set_view_mode(ViewMode::Preview);
                        self.eng.sem_log.log_human(ts, semantic::NODE_TAB_PREVIEW, "ui.key_view", "Preview", "Alt+3");
                        return true;
                    }
                    0x34 => {
                        self.eng.set_view_mode(ViewMode::Graph);
                        self.eng.sem_log.log_human(ts, semantic::NODE_TAB_GRAPH, "ui.key_view", "Graph", "Alt+4");
                        return true;
                    }
                    VK_LEFT => {
                        let ok = self.eng.nav_back();
                        if ok {
                            self.eng.sem_log.log_human(ts, semantic::NODE_BTN_NAV_BACK, "ui.nav_back", "History", "Alt+Left");
                        }
                        return ok;
                    }
                    VK_RIGHT => {
                        let ok = self.eng.nav_forward();
                        if ok {
                            self.eng.sem_log.log_human(ts, semantic::NODE_BTN_NAV_FORWARD, "ui.nav_fwd", "History", "Alt+Right");
                        }
                        return ok;
                    }
                    VK_UP => {
                        if self.eng.select_filtered_delta(-1) {
                            let _ = storage::save_config(&self.eng.serialize_config());
                            let slug = self.eng.active_note().slug.clone();
                            self.eng.sem_log.log_human(ts, semantic::NODE_SCROLL_NOTES, "ui.note_prev", &slug, "Alt+Up");
                            return true;
                        }
                        return false;
                    }
                    VK_DOWN => {
                        if self.eng.select_filtered_delta(1) {
                            let _ = storage::save_config(&self.eng.serialize_config());
                            let slug = self.eng.active_note().slug.clone();
                            self.eng.sem_log.log_human(ts, semantic::NODE_SCROLL_NOTES, "ui.note_next", &slug, "Alt+Down");
                            return true;
                        }
                        return false;
                    }
                    _ => return false,
                }
            }

            if ctrl {
                match vk {
                    VK_TAB => {
                        self.cycle_focus(shift);
                        self.eng.sem_log.log_human(ts, semantic::NID_APP_CTL, "ui.focus_cycle", "Focus", "Ctrl+Tab");
                        return true;
                    }
                    0x53 => {
                        self.eng.sem_log.log_human(ts, semantic::NODE_BTN_SAVE_NOTE, "ui.note_save", "Save Note", "Ctrl+S");
                        self.save_active_to_disk(LogActor::Human);
                        return true;
                    } // Ctrl+S
                    0x4E => {
                        self.eng.create_new_note();
                        let path = storage::note_path(&self.eng.active_note().slug);
                        let slug = self.eng.active_note().slug.clone();
                        let _ = storage::save_note(self.eng.active_note());
                        let _ = storage::save_config(&self.eng.serialize_config());
                        self.eng.sem_log.log_human(ts, semantic::NODE_BTN_NEW_NOTE, "ui.note_new", &slug, "Ctrl+N");
                        self.eng.sem_log.log_file(ts, LogActor::Human, "note.create", &path, "Ctrl+N");
                        self.sync_cursor_scroll();
                        return true;
                    } // Ctrl+N
                    0x46 => {
                        self.eng.focus = FocusArea::Search;
                        self.eng.set_status("Search notes and tags...", true);
                        self.eng.sem_log.log_human(ts, semantic::NODE_INPUT_SEARCH, "ui.focus", "Search Notes", "Ctrl+F");
                        return true;
                    } // Ctrl+F
                    0x45 => {
                        let next = match self.eng.view_mode {
                            ViewMode::Split => ViewMode::Edit,
                            ViewMode::Edit => ViewMode::Preview,
                            ViewMode::Preview | ViewMode::Graph => ViewMode::Split,
                        };
                        self.eng.set_view_mode(next);
                        self.eng.sem_log.log_human(ts, semantic::NID_APP_CTL, "ui.view", next.label(), "Ctrl+E");
                        return true;
                    } // Ctrl+E
                    0x47 => {
                        let next = if self.eng.view_mode == ViewMode::Graph {
                            ViewMode::Split
                        } else {
                            ViewMode::Graph
                        };
                        self.eng.set_view_mode(next);
                        self.eng.sem_log.log_human(ts, semantic::NODE_TAB_GRAPH, "ui.view", next.label(), "Ctrl+G");
                        return true;
                    } // Ctrl+G
                    0x5A if shift => {
                        let ok = self.eng.redo();
                        if ok {
                            self.eng.sem_log.log_human(ts, semantic::NODE_BTN_REDO, "ui.redo", "Redo", "Ctrl+Shift+Z");
                            self.sync_cursor_scroll();
                        }
                        return ok;
                    }
                    0x5A => {
                        let ok = self.eng.undo();
                        if ok {
                            self.eng.sem_log.log_human(ts, semantic::NODE_BTN_UNDO, "ui.undo", "Undo", "Ctrl+Z");
                            self.sync_cursor_scroll();
                        }
                        return ok;
                    }
                    0x59 => {
                        let ok = self.eng.redo();
                        if ok {
                            self.eng.sem_log.log_human(ts, semantic::NODE_BTN_REDO, "ui.redo", "Redo", "Ctrl+Y");
                            self.sync_cursor_scroll();
                        }
                        return ok;
                    }
                    0x43 => {
                        let text = self.eng.active_note().body.clone();
                        let _ = clipboard::fs_set(clipboard::CF_UTF8, text.as_bytes());
                        self.eng.set_status("Copied note Markdown to clipboard", true);
                        self.eng.sem_log.log_human(ts, semantic::NODE_DOC_EDITOR, "ui.copy", "Clipboard", &format!("{} B", text.len()));
                        return true;
                    } // Ctrl+C
                    0x56 => {
                        if let Some(bytes) = clipboard::fs_get(clipboard::CF_UTF8) {
                            if let Ok(text) = core::str::from_utf8(&bytes) {
                                let clean: String = text
                                    .chars()
                                    .filter(|&c| c != '\r')
                                    .take(2048)
                                    .collect();
                                match self.eng.focus {
                                    FocusArea::Search => {
                                        let flat: String = clean.chars().filter(|&c| c != '\n').take(32).collect();
                                        self.eng.search_query.push_str(&flat);
                                        self.eng.sem_log.log_human(ts, semantic::NODE_INPUT_SEARCH, "ui.paste", "Search", &format!("{} B", flat.len()));
                                        return true;
                                    }
                                    FocusArea::Title => {
                                        let flat: String = clean.chars().filter(|&c| c != '\n').take(48).collect();
                                        self.eng.title_draft.push_str(&flat);
                                        self.eng.sem_log.log_human(ts, semantic::NODE_INPUT_TITLE, "ui.paste", "Note Title", &format!("{} B", flat.len()));
                                        return true;
                                    }
                                    _ => {
                                        if self.eng.insert_text(&clean) {
                                            self.sync_cursor_scroll();
                                            self.eng.set_status("Pasted from clipboard", true);
                                            self.eng.sem_log.log_human(ts, semantic::NODE_DOC_EDITOR, "ui.paste", "Markdown Editor", &format!("{} B", clean.len()));
                                            return true;
                                        }
                                    }
                                }
                            }
                        }
                        return false;
                    } // Ctrl+V
                    _ => return false,
                }
            }

            // Focused text fields: Search or Title
            match self.eng.focus {
                FocusArea::Search => match vk {
                    VK_ESCAPE => {
                        if !self.eng.search_query.is_empty() {
                            self.eng.search_query.clear();
                            self.eng.set_status("Cleared search filter", true);
                        } else if self.eng.active_tag.is_some() {
                            self.eng.active_tag = None;
                            self.eng.set_status("Cleared tag filter", true);
                        }
                        self.eng.focus = if matches!(self.eng.view_mode, ViewMode::Split | ViewMode::Edit) {
                            FocusArea::Editor
                        } else {
                            FocusArea::None
                        };
                        self.eng.sem_log.log_human(ts, semantic::NODE_INPUT_SEARCH, "ui.search_clear", "Search", "Esc");
                        return true;
                    }
                    VK_TAB => {
                        self.cycle_focus(shift);
                        return true;
                    }
                    VK_UP => {
                        if self.eng.select_filtered_delta(-1) {
                            let _ = storage::save_config(&self.eng.serialize_config());
                            return true;
                        }
                        return false;
                    }
                    VK_DOWN => {
                        if self.eng.select_filtered_delta(1) {
                            let _ = storage::save_config(&self.eng.serialize_config());
                            return true;
                        }
                        return false;
                    }
                    VK_RETURN => {
                        let filtered = self.eng.filtered_note_indices();
                        if !filtered.contains(&self.eng.active_idx) {
                            if let Some(&idx) = filtered.first() {
                                self.eng.select_note(idx, true);
                                let _ = storage::save_config(&self.eng.serialize_config());
                            }
                        }
                        self.eng.focus = if matches!(self.eng.view_mode, ViewMode::Split | ViewMode::Edit) {
                            FocusArea::Editor
                        } else {
                            FocusArea::None
                        };
                        return true;
                    }
                    VK_BACK => {
                        self.eng.search_query.pop();
                        self.eng.note_list_scroll = 0;
                        self.eng.sem_log.log_human(ts, semantic::NODE_INPUT_SEARCH, "ui.type", "Search Notes", "backspace");
                        return true;
                    }
                    _ => {
                        if let Some(ch) = decode_printable(vk, mods, input) {
                            if self.eng.search_query.len() < 36 {
                                self.eng.search_query.push(ch);
                                self.eng.note_list_scroll = 0;
                                self.eng.sem_log.log_human(ts, semantic::NODE_INPUT_SEARCH, "ui.type", "Search Notes", "char");
                                return true;
                            }
                        }
                        return false;
                    }
                },
                FocusArea::Title => match vk {
                    VK_ESCAPE => {
                        self.eng.title_draft = self.eng.active_note().title.clone();
                        self.eng.focus = if matches!(self.eng.view_mode, ViewMode::Split | ViewMode::Edit) {
                            FocusArea::Editor
                        } else {
                            FocusArea::None
                        };
                        self.eng.set_status("Title edit cancelled", true);
                        return true;
                    }
                    VK_TAB => {
                        self.cycle_focus(shift);
                        return true;
                    }
                    VK_RETURN => {
                        if let Some((old_slug, new_slug)) = self.eng.commit_title_rename() {
                            storage::rename_note_file(&old_slug, &new_slug);
                            self.eng.sem_log.log_file(ts, LogActor::Human, "note.rename", &storage::note_path(&new_slug), &format!("from {old_slug}"));
                        }
                        let _ = storage::save_note(self.eng.active_note());
                        let _ = storage::save_config(&self.eng.serialize_config());
                        self.eng.focus = if matches!(self.eng.view_mode, ViewMode::Split | ViewMode::Edit) {
                            FocusArea::Editor
                        } else {
                            FocusArea::None
                        };
                        let title = self.eng.active_note().title.clone();
                        self.eng.sem_log.log_human(ts, semantic::NODE_INPUT_TITLE, "ui.note_rename", &title, "Enter");
                        return true;
                    }
                    VK_BACK => {
                        self.eng.title_draft.pop();
                        self.eng.sem_log.log_human(ts, semantic::NODE_INPUT_TITLE, "ui.type", "Note Title", "backspace");
                        return true;
                    }
                    _ => {
                        if let Some(ch) = decode_printable(vk, mods, input) {
                            if self.eng.title_draft.len() < 48 {
                                self.eng.title_draft.push(ch);
                                self.eng.sem_log.log_human(ts, semantic::NODE_INPUT_TITLE, "ui.type", "Note Title", "char");
                                return true;
                            }
                        }
                        return false;
                    }
                },
                FocusArea::Editor => {
                    match vk {
                        VK_ESCAPE => {
                            if self.eng.delete_armed {
                                self.eng.delete_armed = false;
                                self.eng.set_status("Delete cancelled", true);
                            } else if !self.eng.search_query.is_empty() || self.eng.active_tag.is_some() {
                                self.eng.search_query.clear();
                                self.eng.active_tag = None;
                                self.eng.note_list_scroll = 0;
                                self.eng.set_status("Cleared active filters", true);
                            }
                            return true;
                        }
                        VK_RETURN => {
                            let ok = self.eng.insert_char('\n');
                            if ok {
                                self.sync_cursor_scroll();
                                self.eng.sem_log.log_human(ts, semantic::NODE_DOC_EDITOR, "ui.edit", "Markdown Editor", "newline");
                            }
                            return ok;
                        }
                        VK_TAB => {
                            if shift {
                                self.cycle_focus(true);
                                return true;
                            }
                            let ok = self.eng.insert_text("  ");
                            if ok {
                                self.sync_cursor_scroll();
                                self.eng.sem_log.log_human(ts, semantic::NODE_DOC_EDITOR, "ui.edit", "Markdown Editor", "indent");
                            }
                            return ok;
                        }
                        VK_BACK => {
                            let ok = self.eng.backspace();
                            if ok {
                                self.sync_cursor_scroll();
                                self.eng.sem_log.log_human(ts, semantic::NODE_DOC_EDITOR, "ui.edit", "Markdown Editor", "backspace");
                            }
                            return ok;
                        }
                        VK_DELETE => {
                            let ok = self.eng.delete_forward();
                            if ok {
                                self.sync_cursor_scroll();
                                self.eng.sem_log.log_human(ts, semantic::NODE_DOC_EDITOR, "ui.edit", "Markdown Editor", "delete");
                            }
                            return ok;
                        }
                        VK_LEFT => { self.eng.move_left(); self.sync_cursor_scroll(); return true; }
                        VK_RIGHT => { self.eng.move_right(); self.sync_cursor_scroll(); return true; }
                        VK_UP => { self.eng.move_vertical(-1); self.sync_cursor_scroll(); return true; }
                        VK_DOWN => { self.eng.move_vertical(1); self.sync_cursor_scroll(); return true; }
                        VK_HOME => { self.eng.move_home(); self.sync_cursor_scroll(); return true; }
                        VK_END => { self.eng.move_end(); self.sync_cursor_scroll(); return true; }
                        VK_PRIOR => {
                            for _ in 0..8 { self.eng.move_vertical(-1); }
                            self.sync_cursor_scroll();
                            self.eng.sem_log.log_human(ts, semantic::NODE_DOC_EDITOR, "ui.scroll", "Markdown Editor", "page_up");
                            return true;
                        }
                        VK_NEXT => {
                            for _ in 0..8 { self.eng.move_vertical(1); }
                            self.sync_cursor_scroll();
                            self.eng.sem_log.log_human(ts, semantic::NODE_DOC_EDITOR, "ui.scroll", "Markdown Editor", "page_down");
                            return true;
                        }
                        _ => {
                            if let Some(ch) = decode_printable(vk, mods, input) {
                                let ok = self.eng.insert_char(ch);
                                if ok {
                                    self.sync_cursor_scroll();
                                    self.eng.sem_log.log_human(ts, semantic::NODE_DOC_EDITOR, "ui.type", "Markdown Editor", "char");
                                }
                                return ok;
                            }
                            return false;
                        }
                    }
                }
                FocusArea::None => match vk {
                    VK_TAB => {
                        self.cycle_focus(shift);
                        return true;
                    }
                    VK_ESCAPE => {
                        if self.eng.delete_armed {
                            self.eng.delete_armed = false;
                            self.eng.set_status("Delete cancelled", true);
                            return true;
                        }
                        if !self.eng.search_query.is_empty() || self.eng.active_tag.is_some() {
                            self.eng.search_query.clear();
                            self.eng.active_tag = None;
                            self.eng.note_list_scroll = 0;
                            self.eng.set_status("Cleared active filters", true);
                            return true;
                        }
                        return false;
                    }
                    VK_LEFT if self.eng.view_mode == ViewMode::Graph => {
                        if self.eng.select_filtered_delta(-1) {
                            let _ = storage::save_config(&self.eng.serialize_config());
                            return true;
                        }
                        return false;
                    }
                    VK_RIGHT if self.eng.view_mode == ViewMode::Graph => {
                        if self.eng.select_filtered_delta(1) {
                            let _ = storage::save_config(&self.eng.serialize_config());
                            return true;
                        }
                        return false;
                    }
                    VK_UP => {
                        if self.eng.view_mode == ViewMode::Graph {
                            if self.eng.select_filtered_delta(-1) {
                                let _ = storage::save_config(&self.eng.serialize_config());
                                return true;
                            }
                            return false;
                        }
                        self.eng.preview_scroll = (self.eng.preview_scroll - 28).max(0);
                        return true;
                    }
                    VK_DOWN => {
                        if self.eng.view_mode == ViewMode::Graph {
                            if self.eng.select_filtered_delta(1) {
                                let _ = storage::save_config(&self.eng.serialize_config());
                                return true;
                            }
                            return false;
                        }
                        self.scroll_preview(28);
                        return true;
                    }
                    VK_PRIOR => {
                        self.eng.preview_scroll = (self.eng.preview_scroll - 160).max(0);
                        return true;
                    }
                    VK_NEXT => {
                        self.scroll_preview(160);
                        return true;
                    }
                    VK_RETURN if self.eng.view_mode == ViewMode::Graph => {
                        self.eng.set_view_mode(ViewMode::Split);
                        let _ = storage::save_config(&self.eng.serialize_config());
                        return true;
                    }
                    _ => {
                        if let Some(ch) = vk_to_ascii(vk, mods) {
                            match ch {
                                b'1' => { self.eng.set_view_mode(ViewMode::Split); return true; }
                                b'2' => { self.eng.set_view_mode(ViewMode::Edit); return true; }
                                b'3' => { self.eng.set_view_mode(ViewMode::Preview); return true; }
                                b'4' => { self.eng.set_view_mode(ViewMode::Graph); return true; }
                                _ => {}
                            }
                        }
                        return false;
                    }
                },
            }
        }

        fn scroll_preview(&mut self, delta: i32) {
            let vp = layout::preview_body_rect(self.eng.view_mode);
            let max_s = (self.preview_content_h - vp.height()).max(0);
            self.eng.preview_scroll = (self.eng.preview_scroll + delta).clamp(0, max_s);
        }

        fn cursor_for_hover(&self) -> u32 {
            if self.hover_preview_hit.is_some() || self.hover_graph_node.is_some() {
                return CURSOR_HAND;
            }
            match self.hover {
                Some(HitTarget::SearchInput | HitTarget::TitleInput | HitTarget::EditorBody) => {
                    CURSOR_IBEAM
                }
                Some(HitTarget::PreviewBody | HitTarget::GraphCanvas) => CURSOR_ARROW,
                Some(_) => CURSOR_HAND,
                None => CURSOR_ARROW,
            }
        }

        // ====================================================================
        // Rendering
        // ====================================================================

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            self.refresh_editor_rows();
            self.preview_hits.clear();

            let mut surf = client.surface_mut(win);
            let bounds = surf.bounds();

            widgets::draw_window_frame(
                &mut surf,
                font,
                "WikiNote — Local Markdown Knowledge Base",
                win.active,
                true,
            );
            surf.fill_rect(
                Rect::new(1, layout::TOOLBAR_Y, bounds.right - 1, bounds.bottom - 1),
                BG_BASE,
            );

            self.draw_toolbar(&mut surf, font);
            self.draw_sidebar(&mut surf, font);
            self.draw_center(&mut surf, font);
            self.draw_inspector(&mut surf, font);
            self.draw_status_bar(&mut surf, font);

            drop(surf);
            let _ = client.commit_full(win);
        }

        fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let bar = layout::toolbar_rect();
            surf.fill_rect(bar, BG_TOOLBAR);
            surf.fill_rect(Rect::new(bar.left, bar.bottom - 1, bar.right, bar.bottom), DIVIDER);

            draw_pill_btn(
                surf,
                font,
                layout::nav_back_rect(),
                "<",
                false,
                self.eng.can_go_back(),
                self.hover == Some(HitTarget::NavBack),
            );
            draw_pill_btn(
                surf,
                font,
                layout::nav_forward_rect(),
                ">",
                false,
                self.eng.can_go_forward(),
                self.hover == Some(HitTarget::NavForward),
            );
            draw_primary_btn(
                surf,
                font,
                layout::new_note_rect(),
                "+ New",
                self.hover == Some(HitTarget::NewNote),
            );
            let save_lbl = if self.eng.active_note().dirty { "Save*" } else { "Save" };
            draw_pill_btn(
                surf,
                font,
                layout::save_note_rect(),
                save_lbl,
                self.eng.active_note().dirty,
                true,
                self.hover == Some(HitTarget::SaveNote),
            );
            let pin_lbl = if self.eng.active_note().pinned { "Pinned" } else { "Pin" };
            draw_pill_btn(
                surf,
                font,
                layout::pin_note_rect(),
                pin_lbl,
                self.eng.active_note().pinned,
                true,
                self.hover == Some(HitTarget::PinNote),
            );
            draw_danger_btn(
                surf,
                font,
                layout::delete_note_rect(),
                if self.eng.delete_armed { "Sure?" } else { "Del" },
                self.eng.delete_armed,
                self.eng.notes.len() > 1,
                self.hover == Some(HitTarget::DeleteNote),
            );

            surf.fill_rect(Rect::from_xywh(304, 41, 1, 22), DIVIDER);

            // Segmented View Mode Tabs: Split | Edit | Preview | Graph
            for tab in ViewMode::ALL {
                let r = layout::view_tab_rect(tab);
                let active = self.eng.view_mode == tab;
                let hovered = self.hover == Some(HitTarget::ViewTab(tab));
                let bg = if active {
                    VIOLET_BG
                } else if hovered {
                    BG_HOVER
                } else {
                    BG_CARD
                };
                let border = if active {
                    LAVENDER
                } else if hovered {
                    BORDER_BRIGHT
                } else {
                    BORDER_SUBTLE
                };
                let ink = if active { LAVENDER_BRIGHT } else { TEXT_SUB };
                surf.fill_rounded_rect(r, 6, bg);
                surf.draw_rounded_outline(r, 6, border);
                let w = if active { fonts::Weight::Bold } else { fonts::Weight::Regular };
                let tw = fonts::text_width(w, 12, tab.label());
                fonts::draw_text(
                    surf,
                    font,
                    w,
                    12,
                    r.left + ((r.width() - tw) / 2).max(2),
                    r.top + (r.height() - FONT_H) / 2,
                    tab.label(),
                    ink,
                    r,
                );
            }

            surf.fill_rect(Rect::from_xywh(600, 41, 1, 22), DIVIDER);

            for ins in QuickInsert::ALL {
                draw_pill_btn(
                    surf,
                    font,
                    layout::quick_insert_rect(ins),
                    ins.label(),
                    false,
                    true,
                    self.hover == Some(HitTarget::QuickInsert(ins)),
                );
            }
        }

        fn draw_sidebar(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let panel = layout::sidebar_rect();
            surf.fill_rounded_rect(panel, 8, BG_PANEL);
            surf.draw_rounded_outline(panel, 8, BORDER_SUBTLE);

            // Search input
            let sr = layout::search_input_rect();
            let s_focused = self.eng.focus == FocusArea::Search;
            surf.fill_rounded_rect(sr, 5, BG_INPUT);
            surf.draw_rounded_outline(sr, 5, if s_focused { LAVENDER } else { BORDER_SUBTLE });
            let text_clip = Rect::new(
                sr.left + 7,
                sr.top + 2,
                if self.eng.search_query.is_empty() { sr.right - 6 } else { sr.right - 22 },
                sr.bottom - 2,
            );
            if self.eng.search_query.is_empty() && !s_focused {
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    12,
                    sr.left + 7,
                    sr.top + (sr.height() - FONT_H) / 2,
                    "Search notes... (^F)",
                    TEXT_DIM,
                    text_clip,
                );
            } else {
                let disp = if s_focused {
                    format!("{}|", self.eng.search_query)
                } else {
                    self.eng.search_query.clone()
                };
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    12,
                    sr.left + 7,
                    sr.top + (sr.height() - FONT_H) / 2,
                    &disp,
                    TEXT_MAIN,
                    text_clip,
                );
            }
            if !self.eng.search_query.is_empty() {
                let cr = layout::search_clear_rect();
                if self.hover == Some(HitTarget::SearchClear) {
                    surf.fill_rounded_rect(cr, 4, ROSE_BG);
                }
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Bold,
                    12,
                    cr.left + 5,
                    cr.top + (cr.height() - FONT_H) / 2,
                    "x",
                    TEXT_SUB,
                    cr,
                );
            }

            // NOTES section header
            let filtered = self.eng.filtered_note_indices();
            let hdr_clip = Rect::new(14, 114, 182, 132);
            fonts::draw_text(surf, font, fonts::Weight::Bold, 12, 16, 115, "NOTES", TEXT_DIM, hdr_clip);
            let cnt_str = format!("{}", filtered.len());
            let badge = Rect::from_xywh(156, 115, 24, 15);
            surf.fill_rounded_rect(badge, 4, BG_CARD);
            let cw = fonts::text_width(fonts::Weight::Bold, 12, &cnt_str);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                badge.left + (badge.width() - cw) / 2,
                badge.top - 1,
                &cnt_str,
                LAVENDER,
                badge,
            );

            // Notes list
            if filtered.is_empty() {
                let empty = Rect::from_xywh(14, 138, 168, 52);
                surf.fill_rounded_rect(empty, 6, BG_INPUT);
                surf.draw_rounded_outline(empty, 6, BORDER_SUBTLE);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 22, 146, "No matching notes", TEXT_SUB, empty);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 22, 166, "Clear search or #tag", TEXT_DIM, empty);
            } else {
                let max_scroll = filtered.len().saturating_sub(SIDEBAR_VISIBLE_NOTES);
                let start = self.eng.note_list_scroll.min(max_scroll);
                for (row, &note_idx) in filtered.iter().skip(start).take(SIDEBAR_VISIBLE_NOTES).enumerate() {
                    let note = &self.eng.notes[note_idx];
                    let r = layout::note_row_rect(row);
                    let active = note_idx == self.eng.active_idx;
                    let hovered = self.hover == Some(HitTarget::NoteRow(row));
                    let bg = if active {
                        VIOLET_BG
                    } else if hovered {
                        BG_HOVER
                    } else {
                        BG_CARD
                    };
                    let border = if active {
                        LAVENDER
                    } else if hovered {
                        BORDER_BRIGHT
                    } else {
                        BORDER_SUBTLE
                    };
                    surf.fill_rounded_rect(r, 5, bg);
                    surf.draw_rounded_outline(r, 5, border);

                    // Left indicator dot (amber = pinned, lavender = active, dim = regular)
                    let dot_col = if note.pinned {
                        AMBER
                    } else if active {
                        LAVENDER
                    } else {
                        BORDER_BRIGHT
                    };
                    surf.fill_circle(r.left + 7, r.top + r.height() / 2, 3, dot_col, r);

                    // Right link degree badge
                    let deg = self.eng.link_degree(note_idx);
                    let deg_lbl = format!("{deg}L");
                    let deg_w = if deg >= 10 { 24 } else { 20 };
                    let deg_r = Rect::from_xywh(r.right - deg_w - 3, r.top + 5, deg_w, 17);
                    surf.fill_rounded_rect(deg_r, 4, BG_INPUT);
                    let dw = fonts::text_width(fonts::Weight::Regular, 12, &deg_lbl);
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Regular,
                        12,
                        deg_r.left + ((deg_r.width() - dw) / 2).max(1),
                        deg_r.top + (deg_r.height() - FONT_H) / 2,
                        &deg_lbl,
                        if deg > 0 { CYAN } else { TEXT_DIM },
                        deg_r,
                    );

                    let title_raw = if note.dirty {
                        format!("{}*", note.title)
                    } else {
                        note.title.clone()
                    };
                    let weight = if active { fonts::Weight::Bold } else { fonts::Weight::Regular };
                    let t_clip = Rect::new(r.left + 13, r.top, deg_r.left - 4, r.bottom);
                    let title_lbl = fit_text_width(weight, 12, &title_raw, t_clip.width());
                    fonts::draw_text(
                        surf,
                        font,
                        weight,
                        12,
                        r.left + 13,
                        r.top + (r.height() - FONT_H) / 2,
                        &title_lbl,
                        if active { TEXT_MAIN } else { TEXT_BODY },
                        t_clip,
                    );
                }
            }

            // Divider + TAGS section
            surf.fill_rect(Rect::from_xywh(14, 377, 168, 1), DIVIDER);
            let tag_hdr = Rect::new(14, 380, 134, 398);
            fonts::draw_text(surf, font, fonts::Weight::Bold, 12, 16, 381, "TAGS", TEXT_DIM, tag_hdr);
            if self.eng.active_tag.is_some() {
                draw_pill_btn(
                    surf,
                    font,
                    layout::tag_clear_rect(),
                    "All",
                    true,
                    true,
                    self.hover == Some(HitTarget::TagClear),
                );
            }

            let tags = self.eng.all_tags();
            for (idx, tc) in tags.iter().take(SIDEBAR_VISIBLE_TAGS).enumerate() {
                let r = layout::tag_pill_rect(idx);
                let active = self.eng.active_tag.as_deref() == Some(tc.tag.as_str());
                let hovered = self.hover == Some(HitTarget::TagPill(idx));
                let bg = if active {
                    CYAN_BG
                } else if hovered {
                    BG_HOVER
                } else {
                    BG_CARD
                };
                let border = if active { CYAN } else { BORDER_SUBTLE };
                surf.fill_rounded_rect(r, 5, bg);
                surf.draw_rounded_outline(r, 5, border);
                let weight = if active { fonts::Weight::Bold } else { fonts::Weight::Regular };
                let cnt_lbl = format!("{}", tc.count);
                let cnt_w = fonts::text_width(fonts::Weight::Bold, 12, &cnt_lbl);
                let cnt_x = r.right - cnt_w - 5;
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Bold,
                    12,
                    cnt_x,
                    r.top + (r.height() - FONT_H) / 2,
                    &cnt_lbl,
                    if active { TEXT_MAIN } else { TEXT_DIM },
                    r,
                );
                let tag_raw = format!("#{}", tc.tag);
                let tag_clip = Rect::new(r.left + 4, r.top, (cnt_x - 3).max(r.left + 12), r.bottom);
                let tag_lbl = fit_text_width(weight, 12, &tag_raw, tag_clip.width());
                fonts::draw_text(
                    surf,
                    font,
                    weight,
                    12,
                    r.left + 4,
                    r.top + (r.height() - FONT_H) / 2,
                    &tag_lbl,
                    if active { TEXT_MAIN } else { CYAN },
                    tag_clip,
                );
            }

            // Vault summary footer card
            let stats_r = layout::sidebar_stats_rect();
            surf.fill_rounded_rect(stats_r, 6, BG_INPUT);
            surf.draw_rounded_outline(stats_r, 6, BORDER_SUBTLE);
            let gs = self.eng.graph_stats();
            let line = format!("{}n · {} links · {} tags", gs.total_notes, gs.total_links, gs.unique_tags);
            let lw = fonts::text_width(fonts::Weight::Regular, 12, &line);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                stats_r.left + ((stats_r.width() - lw) / 2).max(4),
                stats_r.top + (stats_r.height() - FONT_H) / 2,
                &line,
                TEXT_SUB,
                stats_r,
            );
        }

        fn draw_center(&mut self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let panel = layout::center_panel_rect();
            surf.fill_rounded_rect(panel, 8, BG_PANEL);
            surf.draw_rounded_outline(panel, 8, BORDER_SUBTLE);

            if self.eng.view_mode == ViewMode::Graph {
                self.draw_graph_view(surf, font);
                return;
            }

            // Note Title + Filename + Undo/Redo header
            let hdr = layout::note_header_rect();
            surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), DIVIDER);

            let tr = layout::title_input_rect();
            let title_focused = self.eng.focus == FocusArea::Title;
            surf.fill_rounded_rect(tr, 5, if title_focused { BG_INPUT } else { BG_CARD });
            surf.draw_rounded_outline(
                tr,
                5,
                if title_focused { LAVENDER } else { BORDER_SUBTLE },
            );
            let title_clip = Rect::new(tr.left + 8, tr.top + 1, tr.right - 6, tr.bottom - 1);
            let title_disp = if title_focused {
                format!("{}|", self.eng.title_draft)
            } else {
                fit_text_width(
                    fonts::Weight::Bold,
                    14,
                    &self.eng.active_note().title,
                    title_clip.width(),
                )
            };
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                14,
                tr.left + 8,
                tr.top + (tr.height() - FONT_H) / 2,
                &title_disp,
                LAVENDER_BRIGHT,
                title_clip,
            );

            // Slug badge
            let fname_raw = if self.eng.active_note().dirty {
                format!("{} *", self.eng.active_note().filename())
            } else {
                self.eng.active_note().filename()
            };
            let fname_clip = layout::active_file_rect();
            let fname = fit_text_width(fonts::Weight::Regular, 12, &fname_raw, fname_clip.width() - 4);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                fname_clip.left + 2,
                fname_clip.top + (fname_clip.height() - FONT_H) / 2,
                &fname,
                if self.eng.active_note().dirty { AMBER } else { TEXT_DIM },
                fname_clip,
            );

            draw_pill_btn(
                surf,
                font,
                layout::undo_rect(),
                "Undo",
                false,
                self.eng.can_undo(),
                self.hover == Some(HitTarget::Undo),
            );
            draw_pill_btn(
                surf,
                font,
                layout::redo_rect(),
                "Redo",
                false,
                self.eng.can_redo(),
                self.hover == Some(HitTarget::Redo),
            );

            match self.eng.view_mode {
                ViewMode::Split => {
                    self.draw_editor(surf, font, ViewMode::Split);
                    self.draw_preview(surf, font, ViewMode::Split);
                }
                ViewMode::Edit => {
                    self.draw_editor(surf, font, ViewMode::Edit);
                }
                ViewMode::Preview => {
                    self.draw_preview(surf, font, ViewMode::Preview);
                }
                ViewMode::Graph => {}
            }
        }

        fn draw_editor(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, mode: ViewMode) {
            let pane = layout::editor_pane_rect(mode);
            if pane.is_empty() {
                return;
            }
            let focused = self.eng.focus == FocusArea::Editor;
            surf.fill_rounded_rect(pane, 6, BG_INPUT);
            surf.draw_rounded_outline(
                pane,
                6,
                if focused { LAVENDER } else { BORDER_SUBTLE },
            );

            // Micro header bar
            let hdr = Rect::new(pane.left + 1, pane.top + 1, pane.right - 1, pane.top + 19);
            surf.fill_rect(hdr, BG_CARD);
            surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), DIVIDER);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                hdr.left + 8,
                hdr.top + 1,
                "MARKDOWN SOURCE",
                if focused { LAVENDER } else { TEXT_DIM },
                hdr,
            );

            let text_r = layout::editor_text_rect(mode);
            let gutter_r = Rect::new(text_r.left, text_r.top, text_r.left + EDITOR_GUTTER_W, text_r.bottom);
            surf.fill_rect(gutter_r, Color::rgb(13, 17, 29));
            surf.fill_rect(
                Rect::new(gutter_r.right - 1, gutter_r.top, gutter_r.right, gutter_r.bottom),
                DIVIDER,
            );

            let body = &self.eng.active_note().body;
            let cursor = clamp_char_boundary(body, self.eng.cursor);
            let cursor_row_idx = self
                .editor_rows
                .iter()
                .rposition(|r| cursor >= r.byte_start && cursor <= r.byte_end)
                .unwrap_or(0);

            let visible_rows = (text_r.height() / EDITOR_LINE_H).max(1) as usize;
            let text_clip = Rect::new(gutter_r.right + 2, text_r.top, text_r.right - 2, text_r.bottom);

            // Precompute fenced-code state per logical line
            let mut in_fence_line = Vec::new();
            let mut fence = false;
            for line in body.split('\n') {
                let is_fence_delim = line.trim_start().starts_with("```");
                if is_fence_delim {
                    in_fence_line.push(true);
                    fence = !fence;
                } else {
                    in_fence_line.push(fence);
                }
            }

            for vis_i in 0..visible_rows {
                let row_idx = self.eng.editor_scroll + vis_i;
                let Some(row) = self.editor_rows.get(row_idx) else {
                    break;
                };
                let y = text_r.top + (vis_i as i32) * EDITOR_LINE_H;
                let is_cur_row = row_idx == cursor_row_idx;

                if is_cur_row && focused {
                    surf.fill_rect(
                        Rect::from_xywh(gutter_r.right, y, text_r.right - gutter_r.right, EDITOR_LINE_H),
                        BG_LINE_HL,
                    );
                }

                // Line number in gutter
                if !row.is_continuation {
                    let ln = format!("{}", row.line_idx + 1);
                    let lw = fonts::text_width(fonts::Weight::Regular, 12, &ln);
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Regular,
                        12,
                        (gutter_r.right - 4 - lw).max(gutter_r.left + 1),
                        y + (EDITOR_LINE_H - FONT_H) / 2,
                        &ln,
                        if is_cur_row { LAVENDER } else { TEXT_DIM },
                        gutter_r,
                    );
                }

                let start = clamp_char_boundary(body, row.byte_start);
                let end = clamp_char_boundary(body, row.byte_end);
                let seg = &body[start..end];

                // Determine syntax color for line
                let line_color = if in_fence_line.get(row.line_idx).copied().unwrap_or(false) {
                    CYAN
                } else {
                    let logical_start = body[..start].rfind('\n').map(|p| p + 1).unwrap_or(0);
                    let trimmed = body[logical_start..].trim_start();
                    if trimmed.starts_with("# ") || trimmed.starts_with("## ") || trimmed.starts_with("### ") {
                        LAVENDER_BRIGHT
                    } else if trimmed.starts_with("- [x] ") || trimmed.starts_with("- [X] ") {
                        EMERALD
                    } else if trimmed.starts_with("> ") {
                        LAVENDER
                    } else {
                        TEXT_MAIN
                    }
                };

                draw_syntax_editor_segment(
                    surf,
                    font,
                    gutter_r.right + 4,
                    y + (EDITOR_LINE_H - FONT_H) / 2,
                    seg,
                    line_color,
                    text_clip,
                );

                // Crisp caret bar
                if is_cur_row && focused {
                    let cur_in_seg = cursor.saturating_sub(start).min(seg.len());
                    let cur_in_seg = clamp_char_boundary(seg, cur_in_seg);
                    let cx = gutter_r.right
                        + 4
                        + fonts::text_width(fonts::Weight::Regular, 12, &seg[..cur_in_seg]);
                    if cx >= text_clip.left && cx < text_clip.right {
                        surf.fill_rect(Rect::from_xywh(cx, y + 2, 2, EDITOR_LINE_H - 4), LAVENDER_BRIGHT);
                    }
                }
            }

            // Subtle vertical scrollbar when content exceeds viewport
            if self.editor_rows.len() > visible_rows {
                draw_scrollbar(
                    surf,
                    Rect::new(pane.right - 5, text_r.top + 2, pane.right - 2, text_r.bottom - 2),
                    self.eng.editor_scroll as i32,
                    visible_rows as i32,
                    self.editor_rows.len() as i32,
                    if focused { LAVENDER } else { BORDER_BRIGHT },
                );
            }
        }

        fn draw_preview(&mut self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, mode: ViewMode) {
            let pane = layout::preview_pane_rect(mode);
            if pane.is_empty() {
                return;
            }
            surf.fill_rounded_rect(pane, 6, Color::rgb(15, 19, 33));
            surf.draw_rounded_outline(pane, 6, BORDER_SUBTLE);

            let hdr = Rect::new(pane.left + 1, pane.top + 1, pane.right - 1, pane.top + 19);
            surf.fill_rect(hdr, BG_CARD);
            surf.fill_rect(Rect::new(hdr.left, hdr.bottom - 1, hdr.right, hdr.bottom), DIVIDER);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                hdr.left + 8,
                hdr.top + 1,
                "LIVE PREVIEW",
                CYAN,
                hdr,
            );

            let body_r = layout::preview_body_rect(mode);
            let blocks = parse_markdown_blocks(&self.eng.active_note().body);

            let mut y = body_r.top + 4 - self.eng.preview_scroll;
            let content_x = body_r.left + 6;
            let content_right = body_r.right - 6;

            for block in blocks {
                match block {
                    MdBlock::Blank => {
                        y += 7;
                    }
                    MdBlock::Rule { .. } => {
                        if y + 4 >= body_r.top && y + 5 <= body_r.bottom {
                            surf.fill_rect(
                                Rect::new(content_x, y + 4, content_right, y + 5).intersect(body_r),
                                BORDER_BRIGHT,
                            );
                        }
                        y += 12;
                    }
                    MdBlock::Heading { level, text, .. } => {
                        let (px, col, lh) = match level {
                            1 => (16u16, TEXT_MAIN, 24),
                            2 => (14u16, LAVENDER_BRIGHT, 21),
                            _ => (12u16, CYAN, 18),
                        };
                        y = self.draw_wrapped_plain_text(
                            surf,
                            font,
                            fonts::Weight::Bold,
                            px,
                            content_x,
                            y,
                            content_right,
                            lh,
                            &text,
                            col,
                            body_r,
                        );
                        if level == 1 {
                            if y >= body_r.top && y + 1 <= body_r.bottom {
                                surf.fill_rect(
                                    Rect::new(content_x, y, content_right, y + 1).intersect(body_r),
                                    VIOLET_PRIMARY,
                                );
                            }
                            y += 5;
                        } else {
                            y += 2;
                        }
                    }
                    MdBlock::CodeLine { text, .. } => {
                        let box_r = Rect::new(content_x, y, content_right, y + 17);
                        let vis = box_r.intersect(body_r);
                        if y >= body_r.top && y + 14 <= body_r.bottom && !vis.is_empty() {
                            surf.fill_rect(vis, BG_CODE);
                            surf.fill_rect(
                                Rect::new(content_x, y, content_x + 2, y + 17).intersect(body_r),
                                CYAN,
                            );
                            fonts::draw_text(
                                surf,
                                font,
                                fonts::Weight::Regular,
                                12,
                                content_x + 8,
                                y,
                                &text,
                                CYAN,
                                vis,
                            );
                        }
                        y += 17;
                    }
                    MdBlock::BlockQuote { text, .. } => {
                        let start_y = y;
                        let end_y = self.draw_inline_spans_wrapped(
                            surf,
                            font,
                            content_x + 11,
                            y + 2,
                            content_right - 4,
                            18,
                            &parse_inline_spans(&text),
                            LAVENDER,
                            body_r,
                        );
                        let q_h = (end_y - start_y + 2).max(20);
                        if start_y + 16 <= body_r.bottom {
                            let bar = Rect::new(content_x, start_y, content_x + 3, start_y + q_h).intersect(body_r);
                            if !bar.is_empty() {
                                surf.fill_rect(bar, VIOLET_PRIMARY);
                            }
                        }
                        y = start_y + q_h + 3;
                    }
                    MdBlock::TaskItem { checked, text, line_idx } => {
                        let cb_r = Rect::from_xywh(content_x, y + 2, 14, 14);
                        if cb_r.top >= body_r.top && cb_r.bottom <= body_r.bottom {
                            surf.fill_rounded_rect(cb_r, 3, if checked { EMERALD_BG } else { BG_INPUT });
                            surf.draw_rounded_outline(cb_r, 3, if checked { EMERALD } else { BORDER_BRIGHT });
                            if checked {
                                // Crisp checkmark pixels
                                for i in 0..3 {
                                    surf.fill_rect(Rect::from_xywh(cb_r.left + 3 + i, cb_r.top + 7 + i, 2, 2), EMERALD);
                                }
                                for i in 0..5 {
                                    surf.fill_rect(Rect::from_xywh(cb_r.left + 6 + i, cb_r.top + 9 - i, 2, 2), EMERALD);
                                }
                            }
                            self.preview_hits.push(PreviewHit::Checkbox {
                                rect: cb_r,
                                line_idx,
                            });
                        }
                        let base_col = if checked { TEXT_SUB } else { TEXT_BODY };
                        y = self.draw_inline_spans_wrapped(
                            surf,
                            font,
                            content_x + 20,
                            y,
                            content_right,
                            18,
                            &parse_inline_spans(&text),
                            base_col,
                            body_r,
                        );
                        y += 2;
                    }
                    MdBlock::BulletItem { text, .. } => {
                        if y >= body_r.top && y + 14 <= body_r.bottom {
                            surf.fill_circle(content_x + 5, y + 8, 2, LAVENDER, body_r);
                        }
                        y = self.draw_inline_spans_wrapped(
                            surf,
                            font,
                            content_x + 14,
                            y,
                            content_right,
                            18,
                            &parse_inline_spans(&text),
                            TEXT_BODY,
                            body_r,
                        );
                        y += 2;
                    }
                    MdBlock::NumberedItem { prefix, text, .. } => {
                        if y >= body_r.top && y + 14 <= body_r.bottom {
                            fonts::draw_text(
                                surf,
                                font,
                                fonts::Weight::Bold,
                                12,
                                content_x,
                                y,
                                &prefix,
                                LAVENDER,
                                body_r,
                            );
                        }
                        let pw = fonts::text_width(fonts::Weight::Bold, 12, &prefix) + 5;
                        y = self.draw_inline_spans_wrapped(
                            surf,
                            font,
                            content_x + pw,
                            y,
                            content_right,
                            18,
                            &parse_inline_spans(&text),
                            TEXT_BODY,
                            body_r,
                        );
                        y += 2;
                    }
                    MdBlock::Paragraph { text, .. } => {
                        y = self.draw_inline_spans_wrapped(
                            surf,
                            font,
                            content_x,
                            y,
                            content_right,
                            18,
                            &parse_inline_spans(&text),
                            TEXT_BODY,
                            body_r,
                        );
                        y += 3;
                    }
                }
            }

            self.preview_content_h = (y + self.eng.preview_scroll - body_r.top + 16).max(0);
            if self.preview_content_h > body_r.height() {
                draw_scrollbar(
                    surf,
                    Rect::new(pane.right - 5, body_r.top + 2, pane.right - 2, body_r.bottom - 2),
                    self.eng.preview_scroll,
                    body_r.height(),
                    self.preview_content_h,
                    CYAN,
                );
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn draw_wrapped_plain_text(
            &self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            weight: fonts::Weight,
            px: u16,
            x0: i32,
            mut y: i32,
            right: i32,
            line_h: i32,
            text: &str,
            color: Color,
            clip: Rect,
        ) -> i32 {
            let max_w = (right - x0).max(24);
            let glyph_h = (px as i32).max(14);
            let mut line = String::new();
            for word in text.split_whitespace() {
                let candidate = if line.is_empty() {
                    String::from(word)
                } else {
                    format!("{line} {word}")
                };
                if !line.is_empty() && fonts::text_width(weight, px, &candidate) > max_w {
                    if y >= clip.top && y + glyph_h <= clip.bottom {
                        fonts::draw_text(surf, font, weight, px, x0, y, &line, color, clip);
                    }
                    y += line_h;
                    line = String::from(word);
                } else {
                    line = candidate;
                }
            }
            if !line.is_empty() {
                if y >= clip.top && y + glyph_h <= clip.bottom {
                    fonts::draw_text(surf, font, weight, px, x0, y, &line, color, clip);
                }
                y += line_h;
            }
            y
        }

        #[allow(clippy::too_many_arguments)]
        fn draw_inline_spans_wrapped(
            &mut self,
            surf: &mut SurfaceMut<'_>,
            font: &Font8x16<'_>,
            x0: i32,
            mut y: i32,
            right: i32,
            line_h: i32,
            spans: &[InlineSpan],
            base_color: Color,
            clip: Rect,
        ) -> i32 {
            let mut x = x0;
            for span in spans {
                match span {
                    InlineSpan::Text(s) => {
                        for tok in split_keeping_spaces(s) {
                            let w = fonts::text_width(fonts::Weight::Regular, 12, tok);
                            if x > x0 && x + w > right && tok.trim().len() > 0 {
                                x = x0;
                                y += line_h;
                            }
                            if x == x0 && tok.trim().is_empty() {
                                continue;
                            }
                            if y >= clip.top && y + 14 <= clip.bottom {
                                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, x, y, tok, base_color, clip);
                            }
                            x += w;
                        }
                    }
                    InlineSpan::Bold(s) => {
                        for tok in split_keeping_spaces(s) {
                            let w = fonts::text_width(fonts::Weight::Bold, 12, tok);
                            if x > x0 && x + w > right && !tok.trim().is_empty() {
                                x = x0;
                                y += line_h;
                            }
                            if y >= clip.top && y + 14 <= clip.bottom {
                                fonts::draw_text(surf, font, fonts::Weight::Bold, 12, x, y, tok, TEXT_MAIN, clip);
                            }
                            x += w;
                        }
                    }
                    InlineSpan::Italic(s) => {
                        for tok in split_keeping_spaces(s) {
                            let w = fonts::text_width(fonts::Weight::Regular, 12, tok);
                            if x > x0 && x + w > right && !tok.trim().is_empty() {
                                x = x0;
                                y += line_h;
                            }
                            if y >= clip.top && y + 14 <= clip.bottom {
                                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, x, y, tok, LAVENDER, clip);
                            }
                            x += w;
                        }
                    }
                    InlineSpan::Code(code) => {
                        let tw = fonts::text_width(fonts::Weight::Regular, 12, code);
                        let pill_w = tw + 8;
                        if x > x0 && x + pill_w > right {
                            x = x0;
                            y += line_h;
                        }
                        let r = Rect::from_xywh(x, y, pill_w, 16);
                        let vis = r.intersect(clip);
                        if r.top >= clip.top && r.bottom <= clip.bottom && !vis.is_empty() {
                            surf.fill_rounded_rect(vis, 4, BG_CODE);
                            surf.draw_rounded_outline(vis, 4, BORDER_SUBTLE);
                            fonts::draw_text(surf, font, fonts::Weight::Regular, 12, x + 4, y, code, CYAN, vis);
                        }
                        x += pill_w + 2;
                    }
                    InlineSpan::WikiLink { target, display } => {
                        let exists = self.eng.resolve_link_target(target).is_some();
                        let label = if exists {
                            display.clone()
                        } else {
                            format!("+ {display}")
                        };
                        let tw = fonts::text_width(fonts::Weight::Bold, 12, &label);
                        let pill_w = tw + 10;
                        if x > x0 && x + pill_w > right {
                            x = x0;
                            y += line_h;
                        }
                        let r = Rect::from_xywh(x, y, pill_w, 16);
                        let vis = r.intersect(clip);
                        if r.top >= clip.top && r.bottom <= clip.bottom && !vis.is_empty() {
                            let bg = if exists { VIOLET_BG } else { AMBER_BG };
                            let border = if exists { LAVENDER } else { AMBER };
                            let fg = if exists { LAVENDER_BRIGHT } else { AMBER };
                            surf.fill_rounded_rect(vis, 4, bg);
                            surf.draw_rounded_outline(vis, 4, border);
                            fonts::draw_text(surf, font, fonts::Weight::Bold, 12, x + 5, y, &label, fg, vis);
                            self.preview_hits.push(PreviewHit::WikiLink {
                                rect: vis,
                                target: target.clone(),
                            });
                        }
                        x += pill_w + 3;
                    }
                    InlineSpan::Tag(tag) => {
                        let label = format!("#{tag}");
                        let tw = fonts::text_width(fonts::Weight::Bold, 12, &label);
                        let pill_w = tw + 8;
                        if x > x0 && x + pill_w > right {
                            x = x0;
                            y += line_h;
                        }
                        let r = Rect::from_xywh(x, y, pill_w, 16);
                        let vis = r.intersect(clip);
                        if r.top >= clip.top && r.bottom <= clip.bottom && !vis.is_empty() {
                            surf.fill_rounded_rect(vis, 4, CYAN_BG);
                            surf.draw_rounded_outline(vis, 4, CYAN);
                            fonts::draw_text(surf, font, fonts::Weight::Bold, 12, x + 4, y, &label, CYAN, vis);
                            self.preview_hits.push(PreviewHit::Tag {
                                rect: vis,
                                tag: tag.clone(),
                            });
                        }
                        x += pill_w + 3;
                    }
                }
            }
            y + line_h
        }

        fn draw_graph_view(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let stats = self.eng.graph_stats();

            // 4 Analytics Stat Cards across top
            let cards = [
                ("NOTES", format!("{}", stats.total_notes), LAVENDER_BRIGHT, VIOLET_BG),
                ("LINKS", format!("{}", stats.total_links), CYAN, CYAN_BG),
                ("TAGS", format!("{}", stats.unique_tags), EMERALD, EMERALD_BG),
                (
                    "STUB / ORPHAN",
                    format!("{} / {}", stats.unresolved_count, stats.orphan_count),
                    AMBER,
                    AMBER_BG,
                ),
            ];
            for (i, (title, val, col, tint)) in cards.iter().enumerate() {
                let r = layout::graph_stat_card_rect(i);
                surf.fill_rounded_rect(r, 6, BG_CARD);
                surf.draw_rounded_outline(r, 6, BORDER_SUBTLE);
                // Top accent bar
                surf.fill_rect(Rect::from_xywh(r.left + 8, r.top + 1, r.width() - 16, 2), *col);
                fonts::draw_text(surf, font, fonts::Weight::Bold, 12, r.left + 8, r.top + 6, title, TEXT_DIM, r);
                let pill = Rect::from_xywh(r.left + 8, r.top + 23, r.width() - 16, 22);
                surf.fill_rounded_rect(pill, 4, *tint);
                fonts::draw_text(surf, font, fonts::Weight::Bold, 16, pill.left + 8, pill.top + 3, val, *col, pill);
            }

            // Interactive Link Graph Canvas
            let canvas = layout::graph_canvas_rect();
            surf.fill_rounded_rect(canvas, 8, BG_INPUT);
            surf.draw_rounded_outline(canvas, 8, BORDER_SUBTLE);

            // Subtle dot grid background
            let mut gy = canvas.top + 18;
            while gy < canvas.bottom - 8 {
                let mut gx = canvas.left + 18;
                while gx < canvas.right - 8 {
                    surf.put_rgb(gx, gy, Color::rgb(28, 36, 58));
                    gx += 22;
                }
                gy += 22;
            }

            let graph = self.eng.compute_graph_layout(canvas);
            let inner_clip = Rect::new(canvas.left + 2, canvas.top + 2, canvas.right - 2, canvas.bottom - 2);

            // Draw directed edges first (background edges, then active-connected edges on top)
            for pass in 0..2 {
                for edge in &graph.edges {
                    if (pass == 1) != edge.touches_active {
                        continue;
                    }
                    let a = &graph.nodes[edge.from];
                    let b = &graph.nodes[edge.to];
                    let col = if !edge.touches_active {
                        Color::rgb(52, 66, 102)
                    } else if a.is_active {
                        LAVENDER
                    } else {
                        EMERALD
                    };
                    draw_directed_edge(surf, a.cx, a.cy, b.cx, b.cy, b.radius + 3, col, edge.touches_active, inner_clip);
                }
            }

            // Draw nodes and crisp labels
            for (idx, node) in graph.nodes.iter().enumerate() {
                let is_hovered = self.hover_graph_node == Some(idx);
                let is_stub = node.note_idx.is_none();

                if node.is_active {
                    surf.fill_circle(node.cx, node.cy, node.radius + 5, VIOLET_BG, inner_clip);
                } else if is_hovered {
                    surf.fill_circle(node.cx, node.cy, node.radius + 4, BG_HOVER, inner_clip);
                }

                let (fill, ring, ink) = if node.is_active {
                    (VIOLET_PRIMARY, LAVENDER_BRIGHT, TEXT_MAIN)
                } else if is_stub {
                    (AMBER_BG, AMBER, AMBER)
                } else if node.is_neighbor {
                    (CYAN_BG, CYAN, TEXT_MAIN)
                } else {
                    (BG_CARD, BORDER_BRIGHT, TEXT_SUB)
                };

                surf.fill_circle(node.cx, node.cy, node.radius + 1, ring, inner_clip);
                surf.fill_circle(node.cx, node.cy, (node.radius - 1).max(3), fill, inner_clip);

                // Degree / `+` badge inside node circle
                let inner_lbl = if is_stub {
                    String::from("+")
                } else {
                    format!("{}", node.degree)
                };
                let iw = fonts::text_width(fonts::Weight::Bold, 12, &inner_lbl);
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Bold,
                    12,
                    node.cx - iw / 2,
                    node.cy - FONT_H / 2,
                    &inner_lbl,
                    ink,
                    inner_clip,
                );

                // Label pill under node (measured with matching font weight)
                let short = truncate_label(&node.label, 22);
                let lbl_weight = if node.is_active {
                    fonts::Weight::Bold
                } else {
                    fonts::Weight::Regular
                };
                let tw = fonts::text_width(lbl_weight, 12, &short);
                let pill_w = tw + 12;
                let px = (node.cx - pill_w / 2).clamp(inner_clip.left + 4, inner_clip.right - pill_w - 4);
                let py = (node.cy + node.radius + 4).min(inner_clip.bottom - 18);
                let lbl_r = Rect::from_xywh(px, py, pill_w, 16);
                surf.fill_rounded_rect_alpha(lbl_r, 4, Color::rgb(12, 16, 28), 220);
                if node.is_active || is_hovered {
                    surf.draw_rounded_outline(lbl_r, 4, ring);
                }
                fonts::draw_text(
                    surf,
                    font,
                    lbl_weight,
                    12,
                    lbl_r.left + 6,
                    lbl_r.top,
                    &short,
                    if node.is_active { LAVENDER_BRIGHT } else if is_stub { AMBER } else { TEXT_BODY },
                    lbl_r,
                );
            }

            // Bottom Graph Footer: Selected node + Hub Insights + Legend + Open Button
            let foot = layout::graph_footer_rect();
            surf.fill_rounded_rect(foot, 6, BG_CARD);
            surf.draw_rounded_outline(foot, 6, BORDER_SUBTLE);

            let out_n = self.eng.outgoing_links_for(self.eng.active_idx).len();
            let bl_n = self.eng.backlinks_for(self.eng.active_idx).len();
            let info_r = layout::graph_footer_info_rect();
            let left_clip = Rect::new(info_r.left + 10, info_r.top + 4, info_r.right - 4, info_r.bottom - 4);
            let sel_raw = format!(
                "Selected: {} ({} out · {} backlinks)",
                self.eng.active_note().title,
                out_n,
                bl_n
            );
            let sel_line = fit_text_width(fonts::Weight::Bold, 12, &sel_raw, left_clip.width());
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                left_clip.left,
                foot.top + 6,
                &sel_line,
                LAVENDER_BRIGHT,
                left_clip,
            );

            let hub_raw = format!(
                "Top Hub: {} ({}L) · Click node or ←/→",
                stats.top_hub_title, stats.top_hub_degree
            );
            let hub_line = fit_text_width(fonts::Weight::Regular, 12, &hub_raw, left_clip.width());
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                left_clip.left,
                foot.top + 24,
                &hub_line,
                TEXT_SUB,
                left_clip,
            );

            // Color legend dots
            let ly = foot.top + 46;
            let legend = [
                (foot.left + 14, VIOLET_PRIMARY, "Active"),
                (foot.left + 84, CYAN, "Neighbor"),
                (foot.left + 170, EMERALD, "Backlink"),
                (foot.left + 252, AMBER, "Stub (+)"),
            ];
            for (lx, col, text) in legend {
                surf.fill_circle(lx, ly, 4, col, foot);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, lx + 8, ly - 8, text, TEXT_DIM, foot);
            }

            draw_primary_btn(
                surf,
                font,
                layout::graph_open_selected_rect(),
                "Open Note",
                self.hover == Some(HitTarget::GraphOpenSelected),
            );
        }

        fn draw_inspector(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let panel = layout::inspector_rect();
            surf.fill_rounded_rect(panel, 8, BG_PANEL);
            surf.draw_rounded_outline(panel, 8, BORDER_SUBTLE);

            // 1. BACKLINKS (up to 5 visible)
            let bl = self.eng.backlinks_for(self.eng.active_idx);
            draw_section_header(surf, font, 672, 82, 154, "BACKLINKS", bl.len(), EMERALD);
            if bl.is_empty() {
                let empty = Rect::from_xywh(672, 102, 154, 42);
                surf.fill_rounded_rect(empty, 5, BG_INPUT);
                surf.draw_rounded_outline(empty, 5, BORDER_SUBTLE);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 680, 108, "No backlinks yet", TEXT_DIM, empty);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 680, 124, "Link via [[Title]]", TEXT_DIM, empty);
            } else {
                for (row, b) in bl.iter().take(INSPECTOR_VISIBLE_BACKLINKS).enumerate() {
                    let r = layout::backlink_row_rect(row);
                    let hovered = self.hover == Some(HitTarget::BacklinkRow(row));
                    surf.fill_rounded_rect(r, 5, if hovered { BG_HOVER } else { BG_CARD });
                    surf.draw_rounded_outline(r, 5, if hovered { EMERALD } else { BORDER_SUBTLE });
                    surf.fill_rect(Rect::from_xywh(r.left + 1, r.top + 3, 3, r.height() - 6), EMERALD);
                    let clip = Rect::new(r.left + 8, r.top + 1, r.right - 4, r.bottom - 1);
                    let lbl = fit_text_width(fonts::Weight::Bold, 12, &b.source_title, clip.width());
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Bold,
                        12,
                        r.left + 8,
                        r.top + (r.height() - FONT_H) / 2,
                        &lbl,
                        TEXT_MAIN,
                        clip,
                    );
                }
            }

            surf.fill_rect(Rect::from_xywh(672, 223, 154, 1), DIVIDER);

            // 2. OUTGOING LINKS (up to 5 visible)
            let out = self.eng.outgoing_links_for(self.eng.active_idx);
            draw_section_header(surf, font, 672, 228, 154, "OUTGOING", out.len(), LAVENDER);
            if out.is_empty() {
                let empty = Rect::from_xywh(672, 248, 154, 38);
                surf.fill_rounded_rect(empty, 5, BG_INPUT);
                surf.draw_rounded_outline(empty, 5, BORDER_SUBTLE);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 680, 258, "No [[wikilinks]]", TEXT_DIM, empty);
            } else {
                for (row, link) in out.iter().take(INSPECTOR_VISIBLE_OUTGOING).enumerate() {
                    let r = layout::outgoing_row_rect(row);
                    let resolved = link.resolved_idx.is_some();
                    let hovered = self.hover == Some(HitTarget::OutgoingRow(row));
                    let bg = if hovered {
                        BG_HOVER
                    } else if resolved {
                        BG_CARD
                    } else {
                        AMBER_BG
                    };
                    let border = if hovered {
                        if resolved { LAVENDER } else { AMBER }
                    } else if resolved {
                        BORDER_SUBTLE
                    } else {
                        AMBER
                    };
                    surf.fill_rounded_rect(r, 5, bg);
                    surf.draw_rounded_outline(r, 5, border);
                    let dot = if resolved { LAVENDER } else { AMBER };
                    surf.fill_circle(r.left + 9, r.top + r.height() / 2, 3, dot, r);
                    let raw_lbl = if resolved {
                        link.target.clone()
                    } else {
                        format!("+ {}", link.target)
                    };
                    let clip = Rect::new(r.left + 16, r.top, r.right - 4, r.bottom);
                    let lbl = fit_text_width(fonts::Weight::Regular, 12, &raw_lbl, clip.width());
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Regular,
                        12,
                        r.left + 16,
                        r.top + (r.height() - FONT_H) / 2,
                        &lbl,
                        if resolved { TEXT_BODY } else { AMBER },
                        clip,
                    );
                }
            }

            surf.fill_rect(Rect::from_xywh(672, 369, 154, 1), DIVIDER);

            // 3. OUTLINE & NOTE STATS
            let outline = extract_outline(&self.eng.active_note().body);
            draw_section_header(surf, font, 672, 374, 154, "OUTLINE", outline.len(), CYAN);
            for (row, item) in outline.iter().take(INSPECTOR_VISIBLE_OUTLINE).enumerate() {
                let r = layout::outline_row_rect(row);
                let hovered = self.hover == Some(HitTarget::OutlineRow(row));
                if hovered {
                    surf.fill_rounded_rect(r, 4, BG_HOVER);
                }
                let indent = match item.level {
                    1 => 4,
                    2 => 12,
                    _ => 20,
                };
                let col = match item.level {
                    1 => TEXT_MAIN,
                    2 => LAVENDER,
                    _ => CYAN,
                };
                let weight = if item.level == 1 { fonts::Weight::Bold } else { fonts::Weight::Regular };
                let avail_w = (r.width() - indent - 2).max(16);
                let lbl = fit_text_width(weight, 12, &item.text, avail_w);
                fonts::draw_text(
                    surf,
                    font,
                    weight,
                    12,
                    r.left + indent,
                    r.top + 1,
                    &lbl,
                    col,
                    r,
                );
            }

            // Bottom Note Stats + Tasks Progress
            let st_r = layout::inspector_stats_rect();
            surf.fill_rounded_rect(st_r, 6, BG_INPUT);
            surf.draw_rounded_outline(st_r, 6, BORDER_SUBTLE);
            let note = self.eng.active_note();
            let (done, total) = note.task_counts();
            let top_txt = format!("{}w · {} lines", note.word_count(), note.line_count());
            fonts::draw_text(surf, font, fonts::Weight::Regular, 12, st_r.left + 8, st_r.top + 5, &top_txt, TEXT_SUB, st_r);
            let task_txt = if total > 0 {
                format!("Tasks {done}/{total}")
            } else {
                String::from("No tasks")
            };
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                st_r.left + 8,
                st_r.top + 23,
                &task_txt,
                if total > 0 && done == total { EMERALD } else { CYAN },
                st_r,
            );
            // Mini task progress bar
            if total > 0 {
                let bar_bg = Rect::from_xywh(st_r.right - 56, st_r.top + 28, 48, 6);
                surf.fill_rounded_rect(bar_bg, 3, BG_CARD);
                let fill_w = ((bar_bg.width() * (done as i32)) / (total as i32)).max(0);
                if fill_w > 0 {
                    surf.fill_rounded_rect(Rect::from_xywh(bar_bg.left, bar_bg.top, fill_w, 6), 3, EMERALD);
                }
            }
        }

        fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>) {
            let bar = layout::status_rect();
            surf.fill_rect(bar, BG_STATUS);
            surf.fill_rect(Rect::new(bar.left, bar.top, bar.right, bar.top + 1), DIVIDER);

            let dot_col = if self.eng.status_ok { EMERALD } else { ROSE };
            surf.fill_circle(14, bar.top + bar.height() / 2, 4, dot_col, bar);

            let left_clip = Rect::new(24, bar.top + 1, 446, bar.bottom - 1);
            let status_disp = fit_text_width(
                fonts::Weight::Regular,
                12,
                &self.eng.status_msg,
                left_clip.width(),
            );
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                24,
                bar.top + (bar.height() - FONT_H) / 2,
                &status_disp,
                if self.eng.status_ok { TEXT_MAIN } else { ROSE },
                left_clip,
            );

            let (ln, col) = self.eng.cursor_line_col();
            let mid = format!(
                "Ln {ln}, Col {col}  |  {}  |  {}w",
                self.eng.view_mode.label(),
                self.eng.active_note().word_count()
            );
            let mid_clip = Rect::new(450, bar.top + 1, 646, bar.bottom - 1);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                452,
                bar.top + (bar.height() - FONT_H) / 2,
                &mid,
                TEXT_SUB,
                mid_clip,
            );

            let right = "^S Save · ^N New · Alt+1..4";
            let right_clip = Rect::new(650, bar.top + 1, bar.right - 8, bar.bottom - 1);
            let rw = fonts::text_width(fonts::Weight::Regular, 12, right);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                (right_clip.right - rw).max(right_clip.left),
                bar.top + (bar.height() - FONT_H) / 2,
                right,
                LAVENDER,
                right_clip,
            );
        }
    }

    // ========================================================================
    // Drawing Helpers (Zero-Float Integer Primitives)
    // ========================================================================

    fn decode_printable(vk: u16, mods: u32, input: u32) -> Option<char> {
        if let Some(ch) = key_char(vk, mods, input) {
            if !ch.is_control() {
                return Some(ch);
            }
        }
        let b = vk_to_ascii(vk, mods)?;
        if (0x20..=0x7E).contains(&b) {
            Some(b as char)
        } else {
            None
        }
    }

    fn split_keeping_spaces(s: &str) -> Vec<&str> {
        let mut out = Vec::new();
        let bytes = s.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let start = i;
            if bytes[i] == b' ' {
                while i < bytes.len() && bytes[i] == b' ' {
                    i += 1;
                }
            } else {
                while i < bytes.len() && bytes[i] != b' ' {
                    i += 1;
                }
            }
            out.push(&s[start..i]);
        }
        out
    }

    fn truncate_label(s: &str, max_chars: usize) -> String {
        if s.chars().count() <= max_chars {
            return String::from(s);
        }
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }

    /// Truncate `text` with `'…'` based on exact measured pixel width so it never clips mid-glyph.
    fn fit_text_width(weight: fonts::Weight, px: u16, text: &str, max_w: i32) -> String {
        let limit = max_w.max(8);
        if fonts::text_width(weight, px, text) <= limit {
            return String::from(text);
        }
        let ell = "…";
        let ell_w = fonts::text_width(weight, px, ell);
        let budget = (limit - ell_w).max(0);
        let mut last_fit = 0usize;
        for (off, ch) in text.char_indices() {
            let next = off + ch.len_utf8();
            if fonts::text_width(weight, px, &text[..next]) > budget {
                break;
            }
            last_fit = next;
        }
        let mut out = String::from(text[..last_fit].trim_end());
        out.push('…');
        out
    }

    fn draw_scrollbar(
        surf: &mut SurfaceMut<'_>,
        track: Rect,
        scroll: i32,
        visible: i32,
        total: i32,
        thumb_col: Color,
    ) {
        if track.height() <= 8 || total <= visible || visible <= 0 {
            return;
        }
        surf.fill_rounded_rect(track, 1, BG_CARD);
        let max_scroll = (total - visible).max(1);
        let thumb_h = ((track.height() * visible) / total).clamp(16, track.height());
        let avail = (track.height() - thumb_h).max(0);
        let thumb_y = track.top + ((avail * scroll.clamp(0, max_scroll)) / max_scroll);
        surf.fill_rounded_rect(
            Rect::from_xywh(track.left, thumb_y, track.width(), thumb_h),
            1,
            thumb_col,
        );
    }

    /// Draw one wrapped Markdown editor line segment with inline `[[wikilink]]` & `#tag` tinting.
    fn draw_syntax_editor_segment(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        mut x: i32,
        y: i32,
        seg: &str,
        base_color: Color,
        clip: Rect,
    ) {
        let bytes = seg.as_bytes();
        let mut i = 0usize;
        let mut plain_start = 0usize;

        while i < bytes.len() {
            // Highlight [[...]] inside source line
            if i + 1 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
                if let Some(rel) = seg[i + 2..].find("]]") {
                    if i > plain_start {
                        x = fonts::draw_text(
                            surf,
                            font,
                            fonts::Weight::Regular,
                            12,
                            x,
                            y,
                            &seg[plain_start..i],
                            base_color,
                            clip,
                        );
                    }
                    let end = i + 2 + rel + 2;
                    x = fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Regular,
                        12,
                        x,
                        y,
                        &seg[i..end],
                        LAVENDER,
                        clip,
                    );
                    i = end;
                    plain_start = i;
                    continue;
                }
            }
            // Highlight #tag inside source line
            if bytes[i] == b'#'
                && (i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b'(')
                && i + 1 < bytes.len()
                && bytes[i + 1].is_ascii_alphabetic()
            {
                if i > plain_start {
                    x = fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Regular,
                        12,
                        x,
                        y,
                        &seg[plain_start..i],
                        base_color,
                        clip,
                    );
                }
                let mut end = i + 1;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'-' || bytes[end] == b'_')
                {
                    end += 1;
                }
                x = fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    12,
                    x,
                    y,
                    &seg[i..end],
                    CYAN,
                    clip,
                );
                i = end;
                plain_start = i;
                continue;
            }
            i += 1;
        }
        if plain_start < seg.len() {
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Regular,
                12,
                x,
                y,
                &seg[plain_start..],
                base_color,
                clip,
            );
        }
    }

    fn draw_section_header(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        x: i32,
        y: i32,
        w: i32,
        title: &str,
        count: usize,
        accent: Color,
    ) {
        let clip = Rect::from_xywh(x, y, w, 18);
        fonts::draw_text(surf, font, fonts::Weight::Bold, 12, x + 2, y + 1, title, TEXT_DIM, clip);
        let cnt = format!("{count}");
        let badge = Rect::from_xywh(x + w - 24, y + 1, 24, 15);
        surf.fill_rounded_rect(badge, 4, BG_CARD);
        let cw = fonts::text_width(fonts::Weight::Bold, 12, &cnt);
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Bold,
            12,
            badge.left + (badge.width() - cw) / 2,
            badge.top - 1,
            &cnt,
            accent,
            badge,
        );
    }

    fn draw_pill_btn(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        enabled: bool,
        hovered: bool,
    ) {
        let bg = if !enabled {
            BG_PANEL
        } else if active {
            VIOLET_BG
        } else if hovered {
            BG_HOVER
        } else {
            BG_CARD
        };
        let border = if !enabled {
            DIVIDER
        } else if active {
            LAVENDER
        } else if hovered {
            BORDER_BRIGHT
        } else {
            BORDER_SUBTLE
        };
        let ink = if !enabled {
            TEXT_DIM
        } else if active {
            LAVENDER_BRIGHT
        } else {
            TEXT_SUB
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let w = if active { fonts::Weight::Bold } else { fonts::Weight::Regular };
        let tw = fonts::text_width(w, 12, label);
        fonts::draw_text(
            surf,
            font,
            w,
            12,
            rect.left + ((rect.width() - tw) / 2).max(2),
            rect.top + (rect.height() - FONT_H) / 2,
            label,
            ink,
            rect,
        );
    }

    fn draw_primary_btn(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        hovered: bool,
    ) {
        let bg = if hovered { VIOLET_HOVER } else { VIOLET_PRIMARY };
        surf.fill_rounded_rect(rect, 6, bg);
        surf.draw_rounded_outline(rect, 6, LAVENDER);
        let tw = fonts::text_width(fonts::Weight::Bold, 12, label);
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Bold,
            12,
            rect.left + ((rect.width() - tw) / 2).max(2),
            rect.top + (rect.height() - FONT_H) / 2,
            label,
            TEXT_MAIN,
            rect,
        );
    }

    fn draw_danger_btn(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        armed: bool,
        enabled: bool,
        hovered: bool,
    ) {
        let bg = if !enabled {
            BG_PANEL
        } else if armed || hovered {
            ROSE_BG
        } else {
            BG_CARD
        };
        let border = if !enabled {
            DIVIDER
        } else if armed {
            ROSE
        } else if hovered {
            ROSE
        } else {
            BORDER_SUBTLE
        };
        let ink = if !enabled {
            TEXT_DIM
        } else if armed || hovered {
            ROSE
        } else {
            TEXT_SUB
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let w = if armed { fonts::Weight::Bold } else { fonts::Weight::Regular };
        let tw = fonts::text_width(w, 12, label);
        fonts::draw_text(
            surf,
            font,
            w,
            12,
            rect.left + ((rect.width() - tw) / 2).max(2),
            rect.top + (rect.height() - FONT_H) / 2,
            label,
            ink,
            rect,
        );
    }

    /// Integer Bresenham line clipped to `clip`.
    fn draw_line(surf: &mut SurfaceMut<'_>, x0: i32, y0: i32, x1: i32, y1: i32, color: Color, thick: bool, clip: Rect) {
        let mut x = x0;
        let mut y = y0;
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        for _ in 0..1024 {
            if clip.contains_point(x, y) {
                surf.put_rgb(x, y, color);
                if thick && clip.contains_point(x + 1, y) {
                    surf.put_rgb(x + 1, y, color);
                }
            }
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    /// Draw a directed graph edge with a crisp integer arrowhead near the destination node.
    #[allow(clippy::too_many_arguments)]
    fn draw_directed_edge(
        surf: &mut SurfaceMut<'_>,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        dst_pad: i32,
        color: Color,
        thick: bool,
        clip: Rect,
    ) {
        draw_line(surf, x0, y0, x1, y1, color, thick, clip);
        let dx = (x1 - x0) as i64;
        let dy = (y1 - y0) as i64;
        let dist = (dx * dx + dy * dy).isqrt();
        if dist <= (dst_pad as i64) + 10 {
            return;
        }
        // Tip of arrow sits `dst_pad` px back from destination center
        let tip_x = x1 - ((dx * (dst_pad as i64)) / dist) as i32;
        let tip_y = y1 - ((dy * (dst_pad as i64)) / dist) as i32;
        let base_x = x1 - ((dx * ((dst_pad + 8) as i64)) / dist) as i32;
        let base_y = y1 - ((dy * ((dst_pad + 8) as i64)) / dist) as i32;
        let px = ((-dy * 4) / dist) as i32;
        let py = ((dx * 4) / dist) as i32;
        draw_line(surf, tip_x, tip_y, base_x + px, base_y + py, color, false, clip);
        draw_line(surf, tip_x, tip_y, base_x - px, base_y - py, color, false, clip);
    }

    // ========================================================================
    // Entrypoint & Event Loop
    // ========================================================================

    pub fn main(_args: &[u8]) -> i32 {
        let start_ns = userlib::syscall::clock_ns();
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };

        let mut app = WikiNoteApp::new();

        // Brief settle so desktop launch echo and initial theme events arrive cleanly.
        if start_ns > 0 {
            let target_ns = start_ns.saturating_add(1_500_000_000);
            for _ in 0..32 {
                for ev in client.drain_events() {
                    if matches!(ev, UiEvent::Disconnected) {
                        return 0;
                    }
                }
                client.maybe_send_idle_ack(false);
                if client.is_disconnected() {
                    return 0;
                }
                let now = userlib::syscall::clock_ns();
                if now >= target_ns {
                    break;
                }
                let rem = (target_ns - now).min(120_000_000);
                if client.wait_next(&[], rem).is_err() {
                    return 0;
                }
            }
        }

        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "WikiNote",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);
        app.draw(&mut client, &mut win, &font);
        semantic::build_semantic_tree(&app.eng).commit_if_changed(
            &mut client,
            &win,
            &mut semantic_hash,
        );
        let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        app.persist_all_dirty();
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.drag_window = None;
                            app.hover = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let act_id = act.act_id;
                        let pre_tree = semantic::build_semantic_tree(&app.eng);
                        let mut pending_effect = SemanticEffect::None;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut app.eng.sem_log,
                            SemanticLogger::new("wikinote"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) =
                                    semantic::dispatch_with_effect(&mut app.eng, nid, action);
                                if outcome == SemanticOutcome::Ok {
                                    pending_effect = eff;
                                }
                                outcome
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut app.eng.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut app.eng.sem_log, &inner_logs, act_id);
                        if mutated {
                            app.apply_semantic_effect(pending_effect);
                            redraw = true;
                        }
                        let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.persist_all_dirty();
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.persist_all_dirty();
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.drag_window = Some((p.x, p.y));
                                let _ = client.capture_pointer(win.wid, true);
                                continue;
                            }
                            let vis_notes = app.eng.filtered_note_indices().len();
                            let vis_tags = app.eng.all_tags().len();
                            let vis_bl = app.eng.backlinks_for(app.eng.active_idx).len();
                            let vis_out = app.eng.outgoing_links_for(app.eng.active_idx).len();
                            let vis_ol = extract_outline(&app.eng.active_note().body).len();
                            if let Some(target) = layout::hit_test(
                                p.x,
                                p.y,
                                app.eng.view_mode,
                                !app.eng.search_query.is_empty(),
                                app.eng.active_tag.is_some(),
                                vis_notes,
                                vis_tags,
                                vis_bl,
                                vis_out,
                                vis_ol,
                            ) {
                                redraw |= app.handle_hit(target, p.x, p.y);
                            }
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((ox, oy)) = app.drag_window {
                                let nx = p.screen_x - ox;
                                let ny = (p.screen_y - oy).max(0);
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let vis_notes = app.eng.filtered_note_indices().len();
                                let vis_tags = app.eng.all_tags().len();
                                let vis_bl = app.eng.backlinks_for(app.eng.active_idx).len();
                                let vis_out = app.eng.outgoing_links_for(app.eng.active_idx).len();
                                let vis_ol = extract_outline(&app.eng.active_note().body).len();
                                let hit = layout::hit_test(
                                    p.x,
                                    p.y,
                                    app.eng.view_mode,
                                    !app.eng.search_query.is_empty(),
                                    app.eng.active_tag.is_some(),
                                    vis_notes,
                                    vis_tags,
                                    vis_bl,
                                    vis_out,
                                    vis_ol,
                                );
                                let ph = app
                                    .preview_hits
                                    .iter()
                                    .position(|h| h.rect().contains_point(p.x, p.y));
                                let gn = if app.eng.view_mode == ViewMode::Graph
                                    && layout::graph_canvas_rect().contains_point(p.x, p.y)
                                {
                                    let canvas = layout::graph_canvas_rect();
                                    let graph = app.eng.compute_graph_layout(canvas);
                                    graph.nodes.iter().rposition(|n| {
                                        let dx = (p.x - n.cx) as i64;
                                        let dy = (p.y - n.cy) as i64;
                                        let r = (n.radius + 8) as i64;
                                        dx * dx + dy * dy <= r * r
                                    })
                                } else {
                                    None
                                };
                                if app.hover != hit
                                    || app.hover_preview_hit != ph
                                    || app.hover_graph_node != gn
                                {
                                    app.hover = hit;
                                    app.hover_preview_hit = ph;
                                    app.hover_graph_node = gn;
                                    redraw = true;
                                }
                                let _ = client.set_cursor(app.cursor_for_hover());
                            }
                        }
                        POINTER_KIND_UP => {
                            if app.drag_window.take().is_some() {
                                let _ = client.capture_pointer(win.wid, false);
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            let ts = now_ms();
                            let step = if p.wheel > 0 { -1i32 } else { 1i32 };
                            if layout::editor_pane_rect(app.eng.view_mode).contains_point(p.x, p.y) {
                                let text_r = layout::editor_text_rect(app.eng.view_mode);
                                let vis = (text_r.height() / EDITOR_LINE_H).max(1) as usize;
                                let max_s = app.editor_rows.len().saturating_sub(vis);
                                let next = if step < 0 {
                                    app.eng.editor_scroll.saturating_sub(3)
                                } else {
                                    (app.eng.editor_scroll + 3).min(max_s)
                                };
                                if next != app.eng.editor_scroll {
                                    app.eng.editor_scroll = next;
                                    app.eng.sem_log.log_human(
                                        ts,
                                        semantic::NODE_DOC_EDITOR,
                                        "ui.wheel",
                                        "Markdown Editor",
                                        &format!("line={next}"),
                                    );
                                    redraw = true;
                                }
                            } else if layout::preview_pane_rect(app.eng.view_mode)
                                .contains_point(p.x, p.y)
                            {
                                app.scroll_preview(step * 36);
                                app.eng.sem_log.log_human(
                                    ts,
                                    semantic::NODE_PANEL_PREVIEW,
                                    "ui.wheel",
                                    "Live Preview",
                                    &format!("y={}", app.eng.preview_scroll),
                                );
                                redraw = true;
                            } else if layout::sidebar_rect().contains_point(p.x, p.y) {
                                let filtered_n = app.eng.filtered_note_indices().len();
                                let max_s = filtered_n.saturating_sub(SIDEBAR_VISIBLE_NOTES);
                                let next = if step < 0 {
                                    app.eng.note_list_scroll.saturating_sub(1)
                                } else {
                                    (app.eng.note_list_scroll + 1).min(max_s)
                                };
                                if next != app.eng.note_list_scroll {
                                    app.eng.note_list_scroll = next;
                                    app.eng.sem_log.log_human(
                                        ts,
                                        semantic::NODE_SCROLL_NOTES,
                                        "ui.wheel",
                                        "Notes List",
                                        &format!("offset={next}"),
                                    );
                                    redraw = true;
                                }
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            let win_moved = (win.x, win.y) != last_win_pos;
            if redraw {
                app.draw(&mut client, &mut win, &font);
            }
            if redraw || win_moved {
                last_win_pos = (win.x, win.y);
                semantic::build_semantic_tree(&app.eng).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
            }
            let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let eng = engine::VaultEngine::from_notes(engine::starter_notes(), Some("welcome"));
        println!("{}", semantic::schema_json(&eng));
    }
}
