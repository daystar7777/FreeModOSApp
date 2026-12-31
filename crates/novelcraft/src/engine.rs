//! NovelCraft — Authoring engine & state machine.
//! Manages Binder scenes, Corkboard reordering, Story Bible dossiers, Focus Mode,
//! Paper/Dark editor contrast, Snapshots, 24-level Undo/Redo, pure-integer writer metrics,
//! and real publishing exports via `studio_io::FsBackend`.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::export::{build_epub_bytes, build_markdown, build_pdf_bytes, parse_project_json, serialize_project_json};
use crate::model::{
    format_commas, BibleCard, BibleKind, ChapterMeta, DocSnapshot, EditorTheme, FocusField,
    NovelMetrics, Scene, SceneSnapshot, SceneStatus, TextMetrics, ViewMode, GOAL_STEP,
    MAX_DAILY_GOAL, MAX_SNAPSHOTS_PER_SCENE, MAX_UNDO, MIN_DAILY_GOAL,
};
use crate::showcase::{
    build_showcase_bible, build_showcase_chapters, build_showcase_scenes, SHOWCASE_ACTIVE_SCENE_ID,
    SHOWCASE_AUTHOR, SHOWCASE_DAILY_GOAL, SHOWCASE_GENRE, SHOWCASE_TITLE,
};

pub const DEFAULT_PROJECT_PATH: &str = "/home/project.novel.json";
pub const DEFAULT_EPUB_PATH: &str = "/home/novel.epub";
pub const DEFAULT_MD_PATH: &str = "/home/manuscript.md";
pub const DEFAULT_PDF_PATH: &str = "/home/manuscript.pdf";

pub const MAX_BINDER_VISIBLE: usize = 8;
pub const MAX_CORKBOARD_PER_PAGE: usize = 6;
pub const MAX_BIBLE_VISIBLE: usize = 8;

/// Monotonic millisecond timestamp on FreeModOS bare-metal; deterministic `0` on host.
#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

pub struct NovelDocument {
    pub title: String,
    pub author: String,
    pub genre: String,
    pub chapters: Vec<ChapterMeta>,
    pub scenes: Vec<Scene>,
    pub cards: Vec<BibleCard>,
    pub active_scene_id: u32,
    pub active_card_id: u32,
    pub next_scene_id: u32,
    pub next_card_id: u32,

    pub mode: ViewMode,
    pub focus_mode: bool,
    pub editor_theme: EditorTheme,
    pub editor_font_px: u16,
    pub daily_goal: usize,

    pub focus: FocusField,
    pub binder_scroll: usize,
    pub corkboard_page: usize,
    pub bible_scroll: usize,
    pub editor_scroll_lines: usize,

    pub undo_stack: Vec<DocSnapshot>,
    pub redo_stack: Vec<DocSnapshot>,
    pub dirty: bool,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl NovelDocument {
    pub fn new() -> Self {
        let chapters = build_showcase_chapters();
        let scenes = build_showcase_scenes();
        let cards = build_showcase_bible();
        let next_scene_id = scenes.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        let next_card_id = cards.iter().map(|c| c.id).max().unwrap_or(0) + 1;

        let mut doc = Self {
            title: String::from(SHOWCASE_TITLE),
            author: String::from(SHOWCASE_AUTHOR),
            genre: String::from(SHOWCASE_GENRE),
            chapters,
            scenes,
            cards,
            active_scene_id: SHOWCASE_ACTIVE_SCENE_ID,
            active_card_id: 1,
            next_scene_id,
            next_card_id,
            mode: ViewMode::Editor,
            focus_mode: false,
            editor_theme: EditorTheme::DarkGlass,
            editor_font_px: 14,
            daily_goal: SHOWCASE_DAILY_GOAL,
            focus: FocusField::SceneBody,
            binder_scroll: 0,
            corkboard_page: 0,
            bible_scroll: 0,
            editor_scroll_lines: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            dirty: false,
            status: String::new(),
            sem_log: SemanticLogger::new("novelcraft"),
        };
        let m = doc.metrics();
        doc.status = format!(
            "Ready — Scene 1.2 open | {}자 (원고지 {}) | Ctrl+Z/Y Undo, EPUB 3/MD/PDF Export",
            format_commas(m.total.chars_with_spaces),
            m.total.format_wongoji()
        );
        doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "novelcraft",
            &format!(
                "ch={} scenes={} cards={} chars={}",
                m.chapter_count, m.scene_count, doc.cards.len(), m.total.chars_with_spaces
            ),
        );
        doc
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        self.title = String::from(SHOWCASE_TITLE);
        self.author = String::from(SHOWCASE_AUTHOR);
        self.genre = String::from(SHOWCASE_GENRE);
        self.chapters = build_showcase_chapters();
        self.scenes = build_showcase_scenes();
        self.cards = build_showcase_bible();
        self.active_scene_id = SHOWCASE_ACTIVE_SCENE_ID;
        self.active_card_id = 1;
        self.next_scene_id = self.scenes.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        self.next_card_id = self.cards.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        self.daily_goal = SHOWCASE_DAILY_GOAL;
        self.binder_scroll = 0;
        self.corkboard_page = 0;
        self.bible_scroll = 0;
        self.editor_scroll_lines = 0;
        self.dirty = false;
        self.status = String::from("Reloaded showcase: 궤도의 시계공 / The Orbital Clockmaker (4 Ch · 6 Scenes)");
    }

    // ---- Undo / Redo (24-level) ----

    fn take_snapshot(&self) -> DocSnapshot {
        DocSnapshot {
            title: self.title.clone(),
            author: self.author.clone(),
            genre: self.genre.clone(),
            chapters: self.chapters.clone(),
            scenes: self.scenes.clone(),
            cards: self.cards.clone(),
            active_scene_id: self.active_scene_id,
            active_card_id: self.active_card_id,
            daily_goal: self.daily_goal,
        }
    }

    fn apply_snapshot(&mut self, snap: DocSnapshot) {
        self.title = snap.title;
        self.author = snap.author;
        self.genre = snap.genre;
        self.chapters = snap.chapters;
        self.scenes = snap.scenes;
        self.cards = snap.cards;
        self.active_scene_id = snap.active_scene_id;
        self.active_card_id = snap.active_card_id;
        self.daily_goal = snap.daily_goal;
        self.next_scene_id = self.scenes.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        self.next_card_id = self.cards.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        self.clamp_indices();
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.take_snapshot());
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(self.take_snapshot());
        self.apply_snapshot(prev);
        self.dirty = true;
        self.status = format!("Undid change ({} left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.take_snapshot());
        self.apply_snapshot(next);
        self.dirty = true;
        self.status = format!("Redid change ({} left)", self.redo_stack.len());
        true
    }

    // ---- Active Element Accessors ----

    pub fn active_scene_index(&self) -> Option<usize> {
        self.scenes.iter().position(|s| s.id == self.active_scene_id)
    }

    pub fn active_scene(&self) -> Option<&Scene> {
        let idx = self.active_scene_index()?;
        self.scenes.get(idx)
    }

    pub fn active_scene_mut(&mut self) -> Option<&mut Scene> {
        let idx = self.active_scene_index()?;
        self.scenes.get_mut(idx)
    }

    pub fn active_card_index(&self) -> Option<usize> {
        self.cards.iter().position(|c| c.id == self.active_card_id)
    }

    pub fn active_card(&self) -> Option<&BibleCard> {
        let idx = self.active_card_index()?;
        self.cards.get(idx)
    }

    pub fn active_card_mut(&mut self) -> Option<&mut BibleCard> {
        let idx = self.active_card_index()?;
        self.cards.get_mut(idx)
    }

    pub fn chapter_title(&self, chapter_num: u32) -> String {
        self.chapters
            .iter()
            .find(|c| c.number == chapter_num)
            .map(|c| c.title.clone())
            .unwrap_or_else(|| format!("제{chapter_num}장 / Ch.{chapter_num}"))
    }

    fn clamp_indices(&mut self) {
        if self.active_scene_index().is_none() {
            self.active_scene_id = self.scenes.first().map(|s| s.id).unwrap_or(0);
        }
        if self.active_card_index().is_none() {
            self.active_card_id = self.cards.first().map(|c| c.id).unwrap_or(0);
        }
        let max_b_scroll = self.scenes.len().saturating_sub(MAX_BINDER_VISIBLE);
        if self.binder_scroll > max_b_scroll {
            self.binder_scroll = max_b_scroll;
        }
        let total_pages = self.corkboard_total_pages();
        if self.corkboard_page >= total_pages {
            self.corkboard_page = total_pages.saturating_sub(1);
        }
        let max_card_scroll = self.cards.len().saturating_sub(MAX_BIBLE_VISIBLE);
        if self.bible_scroll > max_card_scroll {
            self.bible_scroll = max_card_scroll;
        }
    }

    fn ensure_active_scene_visible(&mut self) {
        if let Some(idx) = self.active_scene_index() {
            if idx < self.binder_scroll {
                self.binder_scroll = idx;
            } else if idx >= self.binder_scroll + MAX_BINDER_VISIBLE {
                self.binder_scroll = idx + 1 - MAX_BINDER_VISIBLE;
            }
            self.corkboard_page = idx / MAX_CORKBOARD_PER_PAGE;
        }
    }

    fn ensure_active_card_visible(&mut self) {
        if let Some(idx) = self.active_card_index() {
            if idx < self.bible_scroll {
                self.bible_scroll = idx;
            } else if idx >= self.bible_scroll + MAX_BIBLE_VISIBLE {
                self.bible_scroll = idx + 1 - MAX_BIBLE_VISIBLE;
            }
        }
    }

    // ---- Live Pure-Integer Metrics ----

    pub fn metrics(&self) -> NovelMetrics {
        let mut total_c_ws = 0usize;
        let mut total_c_no = 0usize;
        let mut total_words = 0usize;
        let mut final_count = 0usize;
        let mut seen_chapters: Vec<u32> = Vec::new();

        for sc in &self.scenes {
            let sm = TextMetrics::from_text(&sc.body);
            total_c_ws = total_c_ws.saturating_add(sm.chars_with_spaces);
            total_c_no = total_c_no.saturating_add(sm.chars_no_spaces);
            total_words = total_words.saturating_add(sm.words);
            if sc.status == SceneStatus::Final {
                final_count += 1;
            }
            if !seen_chapters.contains(&sc.chapter) {
                seen_chapters.push(sc.chapter);
            }
        }

        let total = TextMetrics::from_counts(total_c_ws, total_c_no, total_words);
        let active = self
            .active_scene()
            .map(|s| TextMetrics::from_text(&s.body))
            .unwrap_or_default();

        let goal = self.daily_goal.max(1);
        let goal_pct = (total.chars_with_spaces.saturating_mul(100)) / goal;
        let goal_bar_pct = goal_pct.min(100);

        NovelMetrics {
            total,
            active,
            scene_count: self.scenes.len(),
            chapter_count: seen_chapters.len(),
            final_count,
            daily_goal: self.daily_goal,
            goal_bar_pct,
            goal_pct,
        }
    }

    // ---- View Mode / Theme / Goal Controls ----

    pub fn set_mode(&mut self, mode: ViewMode) {
        self.mode = mode;
        self.focus = match mode {
            ViewMode::Editor => FocusField::SceneBody,
            ViewMode::Corkboard => FocusField::None,
            ViewMode::StoryBible => FocusField::None,
        };
        self.status = format!("Switched to {} mode", mode.label());
    }

    pub fn toggle_focus_mode(&mut self) {
        self.focus_mode = !self.focus_mode;
        if self.focus_mode {
            self.mode = ViewMode::Editor;
            self.focus = FocusField::SceneBody;
            self.status = String::from("Focus Mode ON — Distraction-free manuscript view");
        } else {
            self.status = String::from("Focus Mode OFF — Binder & Inspector restored");
        }
    }

    pub fn toggle_editor_theme(&mut self) {
        self.editor_theme = self.editor_theme.toggle();
        self.status = match self.editor_theme {
            EditorTheme::DarkGlass => String::from("Editor Surface: Warm Dark-Glass"),
            EditorTheme::WarmPaper => String::from("Editor Surface: Warm Ivory Paper"),
        };
    }

    pub fn toggle_editor_font_size(&mut self) {
        self.editor_font_px = if self.editor_font_px <= 14 { 16 } else { 14 };
        self.status = format!("Manuscript Font Size: {}px", self.editor_font_px);
    }

    pub fn set_editor_font_size(&mut self, px: u16) {
        let clamped = if px <= 14 { 14 } else { 16 };
        self.editor_font_px = clamped;
        self.status = format!("Manuscript Font Size: {}px", self.editor_font_px);
    }

    pub fn set_daily_goal(&mut self, goal: usize) {
        let clamped = goal.clamp(MIN_DAILY_GOAL, MAX_DAILY_GOAL);
        if clamped != self.daily_goal {
            self.push_undo();
            self.daily_goal = clamped;
            self.dirty = true;
        }
        let m = self.metrics();
        self.status = format!(
            "Daily Goal: {} chars ({}% complete)",
            format_commas(self.daily_goal),
            m.goal_pct
        );
    }

    pub fn set_active_scene_chapter(&mut self, chapter_num: u32) -> bool {
        let Some(idx) = self.active_scene_index() else {
            return false;
        };
        let next = chapter_num.clamp(1, 24);
        if self.scenes[idx].chapter == next {
            return true;
        }
        self.push_undo();
        self.scenes[idx].chapter = next;
        if !self.chapters.iter().any(|c| c.number == next) {
            self.chapters.push(ChapterMeta {
                number: next,
                title: format!("제{next}장 / Ch.{next}"),
            });
            self.chapters.sort_by_key(|c| c.number);
        }
        self.dirty = true;
        self.status = format!("Assigned '{}' to Chapter {next}", self.scenes[idx].title);
        true
    }

    pub fn rename_chapter(&mut self, chapter_num: u32, title: &str) -> bool {
        let num = chapter_num.clamp(1, 24);
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return false;
        }
        self.push_undo();
        if let Some(ch) = self.chapters.iter_mut().find(|c| c.number == num) {
            ch.title = String::from(trimmed);
        } else {
            self.chapters.push(ChapterMeta {
                number: num,
                title: String::from(trimmed),
            });
            self.chapters.sort_by_key(|c| c.number);
        }
        self.dirty = true;
        self.status = format!("Chapter {num}: {trimmed}");
        true
    }

    pub fn set_active_scene_status(&mut self, status: SceneStatus) -> bool {
        let Some(idx) = self.active_scene_index() else {
            return false;
        };
        if self.scenes[idx].status != status {
            self.push_undo();
            self.scenes[idx].status = status;
            self.dirty = true;
        }
        self.status = format!("Scene '{}' status -> {}", self.scenes[idx].title, status.label());
        true
    }

    pub fn adjust_daily_goal(&mut self, delta: i32) {
        let next = if delta >= 0 {
            self.daily_goal
                .saturating_add(delta as usize)
                .min(MAX_DAILY_GOAL)
        } else {
            self.daily_goal
                .saturating_sub(delta.unsigned_abs() as usize)
                .max(MIN_DAILY_GOAL)
        };
        if next != self.daily_goal {
            self.push_undo();
            self.daily_goal = next;
            self.dirty = true;
            let m = self.metrics();
            self.status = format!(
                "Daily Goal: {} chars ({}% complete)",
                format_commas(self.daily_goal),
                m.goal_pct
            );
        }
    }

    pub fn inc_daily_goal(&mut self) {
        self.adjust_daily_goal(GOAL_STEP as i32);
    }

    pub fn dec_daily_goal(&mut self) {
        self.adjust_daily_goal(-(GOAL_STEP as i32));
    }

    // ---- Scene Navigation & CRUD ----

    pub fn select_scene(&mut self, scene_id: u32) -> bool {
        if let Some(sc) = self.scenes.iter().find(|s| s.id == scene_id) {
            let title = sc.title.clone();
            self.active_scene_id = scene_id;
            self.editor_scroll_lines = 0;
            self.ensure_active_scene_visible();
            self.status = format!("Selected scene: {title}");
            true
        } else {
            false
        }
    }

    pub fn select_scene_by_index(&mut self, idx: usize) -> bool {
        if let Some(id) = self.scenes.get(idx).map(|s| s.id) {
            self.select_scene(id)
        } else {
            false
        }
    }

    pub fn select_prev_scene(&mut self) -> bool {
        if let Some(idx) = self.active_scene_index() {
            if idx > 0 {
                return self.select_scene_by_index(idx - 1);
            }
        }
        false
    }

    pub fn select_next_scene(&mut self) -> bool {
        if let Some(idx) = self.active_scene_index() {
            if idx + 1 < self.scenes.len() {
                return self.select_scene_by_index(idx + 1);
            }
        }
        false
    }

    pub fn open_scene_in_editor(&mut self, scene_id: u32) {
        if self.select_scene(scene_id) {
            self.mode = ViewMode::Editor;
            self.focus = FocusField::SceneBody;
        }
    }

    pub fn add_scene(&mut self) -> u32 {
        self.push_undo();
        let chapter = self.active_scene().map(|s| s.chapter).unwrap_or(1);
        let in_ch = self.scenes.iter().filter(|s| s.chapter == chapter).count() + 1;
        let id = self.next_scene_id;
        self.next_scene_id += 1;
        let title = format!("{chapter}.{in_ch} 새 장면 / New Scene {in_ch}");
        let insert_at = self
            .active_scene_index()
            .map(|i| i + 1)
            .unwrap_or(self.scenes.len());
        self.scenes.insert(
            insert_at,
            Scene {
                id,
                chapter,
                title: title.clone(),
                status: SceneStatus::Outline,
                synopsis: String::from("새 장면의 핵심 사건과 갈등을 요약하세요."),
                notes: String::from("작가 메모"),
                body: String::from("새 장면의 첫 문장을 여기에 작성하세요.\n\nBegin drafting your new scene here."),
                snapshots: Vec::new(),
            },
        );
        self.active_scene_id = id;
        self.editor_scroll_lines = 0;
        self.ensure_active_scene_visible();
        self.dirty = true;
        self.status = format!("Added scene: {title}");
        id
    }

    pub fn duplicate_active_scene(&mut self) -> Option<u32> {
        let idx = self.active_scene_index()?;
        self.push_undo();
        let mut cloned = self.scenes[idx].clone();
        let id = self.next_scene_id;
        self.next_scene_id += 1;
        cloned.id = id;
        cloned.title = format!("{} (Copy)", cloned.title);
        let new_title = cloned.title.clone();
        self.scenes.insert(idx + 1, cloned);
        self.active_scene_id = id;
        self.editor_scroll_lines = 0;
        self.ensure_active_scene_visible();
        self.dirty = true;
        self.status = format!("Duplicated scene: {new_title}");
        Some(id)
    }

    pub fn move_active_scene_up(&mut self) -> bool {
        let Some(idx) = self.active_scene_index() else {
            return false;
        };
        if idx == 0 {
            self.status = String::from("Scene is already first in binder");
            return false;
        }
        self.push_undo();
        self.scenes.swap(idx, idx - 1);
        self.ensure_active_scene_visible();
        self.dirty = true;
        self.status = format!("Moved '{}' up to position {}", self.scenes[idx - 1].title, idx);
        true
    }

    pub fn move_active_scene_down(&mut self) -> bool {
        let Some(idx) = self.active_scene_index() else {
            return false;
        };
        if idx + 1 >= self.scenes.len() {
            self.status = String::from("Scene is already last in binder");
            return false;
        }
        self.push_undo();
        self.scenes.swap(idx, idx + 1);
        self.ensure_active_scene_visible();
        self.dirty = true;
        self.status = format!("Moved '{}' down to position {}", self.scenes[idx + 1].title, idx + 2);
        true
    }

    pub fn delete_active_scene(&mut self) -> bool {
        if self.scenes.len() <= 1 {
            self.status = String::from("Cannot delete the last remaining scene");
            return false;
        }
        let Some(idx) = self.active_scene_index() else {
            return false;
        };
        self.push_undo();
        let removed = self.scenes.remove(idx);
        let next_idx = idx.min(self.scenes.len().saturating_sub(1));
        self.active_scene_id = self.scenes[next_idx].id;
        self.editor_scroll_lines = 0;
        self.clamp_indices();
        self.ensure_active_scene_visible();
        self.dirty = true;
        self.status = format!("Deleted scene: {}", removed.title);
        true
    }

    pub fn cycle_scene_status(&mut self, scene_id: u32) -> Option<SceneStatus> {
        let idx = self.scenes.iter().position(|s| s.id == scene_id)?;
        self.push_undo();
        let next = self.scenes[idx].status.next();
        self.scenes[idx].status = next;
        self.dirty = true;
        self.status = format!("Scene '{}' status -> {}", self.scenes[idx].title, next.label());
        Some(next)
    }

    pub fn cycle_active_scene_status(&mut self) -> Option<SceneStatus> {
        self.cycle_scene_status(self.active_scene_id)
    }

    pub fn change_active_scene_chapter(&mut self, delta: i32) -> bool {
        let Some(idx) = self.active_scene_index() else {
            return false;
        };
        let cur = self.scenes[idx].chapter;
        let next = if delta >= 0 {
            (cur.saturating_add(delta as u32)).min(24)
        } else {
            cur.saturating_sub(delta.unsigned_abs()).max(1)
        };
        if next == cur {
            return false;
        }
        self.push_undo();
        self.scenes[idx].chapter = next;
        if !self.chapters.iter().any(|c| c.number == next) {
            self.chapters.push(ChapterMeta {
                number: next,
                title: format!("제{next}장 / Ch.{next}"),
            });
            self.chapters.sort_by_key(|c| c.number);
        }
        self.dirty = true;
        self.status = format!("Assigned '{}' to Chapter {next}", self.scenes[idx].title);
        true
    }

    pub fn insert_scene_break(&mut self) -> bool {
        let Some(idx) = self.active_scene_index() else {
            return false;
        };
        self.push_undo();
        let body = &mut self.scenes[idx].body;
        if !body.ends_with('\n') && !body.is_empty() {
            body.push('\n');
        }
        body.push_str("\n***\n\n");
        self.dirty = true;
        self.status = String::from("Inserted scene break (***)");
        true
    }

    pub fn take_scene_snapshot(&mut self) -> bool {
        let Some(idx) = self.active_scene_index() else {
            return false;
        };
        self.push_undo();
        let body = self.scenes[idx].body.clone();
        let chars = TextMetrics::from_text(&body).chars_with_spaces;
        let n = self.scenes[idx].snapshots.len() + 1;
        if self.scenes[idx].snapshots.len() >= MAX_SNAPSHOTS_PER_SCENE {
            self.scenes[idx].snapshots.remove(0);
        }
        self.scenes[idx].snapshots.push(SceneSnapshot {
            tag: format!("Snapshot #{n}"),
            body,
            chars_with_spaces: chars,
        });
        self.dirty = true;
        self.status = format!(
            "Saved Snapshot #{} ({} chars) for '{}'",
            self.scenes[idx].snapshots.len(),
            chars,
            self.scenes[idx].title
        );
        true
    }

    pub fn restore_latest_snapshot(&mut self) -> bool {
        let Some(idx) = self.active_scene_index() else {
            return false;
        };
        let Some(snap) = self.scenes[idx].snapshots.last().cloned() else {
            self.status = String::from("No snapshots saved for this scene yet");
            return false;
        };
        self.push_undo();
        self.scenes[idx].body = snap.body;
        self.editor_scroll_lines = 0;
        self.dirty = true;
        self.status = format!("Restored '{}' ({} chars)", snap.tag, snap.chars_with_spaces);
        true
    }

    // ---- Story Bible CRUD ----

    pub fn select_card(&mut self, card_id: u32) -> bool {
        if let Some(card) = self.cards.iter().find(|c| c.id == card_id) {
            let name = card.name.clone();
            self.active_card_id = card_id;
            self.ensure_active_card_visible();
            self.status = format!("Selected Story Bible card: {name}");
            true
        } else {
            false
        }
    }

    pub fn add_bible_card(&mut self, kind: BibleKind) -> u32 {
        self.push_undo();
        let id = self.next_card_id;
        self.next_card_id += 1;
        let n = self.cards.len() + 1;
        let (name, role, traits, notes) = match kind {
            BibleKind::Character => (
                format!("새 인물 {n} / Character {n}"),
                String::from("Supporting Character"),
                String::from("Distinctive trait, motivation"),
                String::from("인물의 배경, 갈등 목표, 극중 아크를 기록하세요."),
            ),
            BibleKind::World => (
                format!("새 설정 {n} / World Entry {n}"),
                String::from("Setting · Lore"),
                String::from("Atmosphere, Rules, Tech"),
                String::from("세계관 장소, 기술 규칙, 역사적 사건을 기록하세요."),
            ),
        };
        self.cards.push(BibleCard {
            id,
            kind,
            name: name.clone(),
            role,
            traits,
            notes,
        });
        self.active_card_id = id;
        self.ensure_active_card_visible();
        self.dirty = true;
        self.status = format!("Added {} card: {name}", kind.label());
        id
    }

    pub fn duplicate_active_card(&mut self) -> Option<u32> {
        let idx = self.active_card_index()?;
        self.push_undo();
        let mut cloned = self.cards[idx].clone();
        let id = self.next_card_id;
        self.next_card_id += 1;
        cloned.id = id;
        cloned.name = format!("{} (Copy)", cloned.name);
        let name = cloned.name.clone();
        self.cards.insert(idx + 1, cloned);
        self.active_card_id = id;
        self.ensure_active_card_visible();
        self.dirty = true;
        self.status = format!("Duplicated card: {name}");
        Some(id)
    }

    pub fn move_active_card_up(&mut self) -> bool {
        let Some(idx) = self.active_card_index() else {
            return false;
        };
        if idx == 0 {
            return false;
        }
        self.push_undo();
        self.cards.swap(idx, idx - 1);
        self.ensure_active_card_visible();
        self.dirty = true;
        self.status = format!("Moved card '{}' up", self.cards[idx - 1].name);
        true
    }

    pub fn move_active_card_down(&mut self) -> bool {
        let Some(idx) = self.active_card_index() else {
            return false;
        };
        if idx + 1 >= self.cards.len() {
            return false;
        }
        self.push_undo();
        self.cards.swap(idx, idx + 1);
        self.ensure_active_card_visible();
        self.dirty = true;
        self.status = format!("Moved card '{}' down", self.cards[idx + 1].name);
        true
    }

    pub fn delete_active_card(&mut self) -> bool {
        if self.cards.len() <= 1 {
            self.status = String::from("Keep at least one Story Bible dossier card");
            return false;
        }
        let Some(idx) = self.active_card_index() else {
            return false;
        };
        self.push_undo();
        let removed = self.cards.remove(idx);
        let next_idx = idx.min(self.cards.len().saturating_sub(1));
        self.active_card_id = self.cards[next_idx].id;
        self.clamp_indices();
        self.ensure_active_card_visible();
        self.dirty = true;
        self.status = format!("Deleted Story Bible card: {}", removed.name);
        true
    }

    pub fn toggle_active_card_kind(&mut self) -> Option<BibleKind> {
        let idx = self.active_card_index()?;
        self.push_undo();
        let next = self.cards[idx].kind.toggle();
        self.cards[idx].kind = next;
        self.dirty = true;
        self.status = format!("Card '{}' kind -> {}", self.cards[idx].name, next.label());
        Some(next)
    }

    // ---- Scrolling / Paging Helpers ----

    pub fn visible_binder_range(&self) -> (usize, usize) {
        let start = self
            .binder_scroll
            .min(self.scenes.len().saturating_sub(MAX_BINDER_VISIBLE));
        let end = (start + MAX_BINDER_VISIBLE).min(self.scenes.len());
        (start, end)
    }

    pub fn scroll_binder(&mut self, delta: i32) {
        let max_s = self.scenes.len().saturating_sub(MAX_BINDER_VISIBLE);
        if delta < 0 {
            self.binder_scroll = self.binder_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.binder_scroll = (self.binder_scroll + delta as usize).min(max_s);
        }
    }

    pub fn corkboard_total_pages(&self) -> usize {
        if self.scenes.is_empty() {
            1
        } else {
            (self.scenes.len() + MAX_CORKBOARD_PER_PAGE - 1) / MAX_CORKBOARD_PER_PAGE
        }
    }

    pub fn visible_corkboard_range(&self) -> (usize, usize) {
        let page = self
            .corkboard_page
            .min(self.corkboard_total_pages().saturating_sub(1));
        let start = page * MAX_CORKBOARD_PER_PAGE;
        let end = (start + MAX_CORKBOARD_PER_PAGE).min(self.scenes.len());
        (start, end)
    }

    pub fn change_corkboard_page(&mut self, delta: i32) {
        let total = self.corkboard_total_pages();
        if delta < 0 {
            self.corkboard_page = self.corkboard_page.saturating_sub(1);
        } else if self.corkboard_page + 1 < total {
            self.corkboard_page += 1;
        }
        self.status = format!("Corkboard page {}/{}", self.corkboard_page + 1, total);
    }

    pub fn visible_bible_range(&self) -> (usize, usize) {
        let start = self
            .bible_scroll
            .min(self.cards.len().saturating_sub(MAX_BIBLE_VISIBLE));
        let end = (start + MAX_BIBLE_VISIBLE).min(self.cards.len());
        (start, end)
    }

    pub fn scroll_bible(&mut self, delta: i32) {
        let max_s = self.cards.len().saturating_sub(MAX_BIBLE_VISIBLE);
        if delta < 0 {
            self.bible_scroll = self.bible_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.bible_scroll = (self.bible_scroll + delta as usize).min(max_s);
        }
    }

    pub fn scroll_editor(&mut self, delta: i32) {
        if delta < 0 {
            self.editor_scroll_lines = self
                .editor_scroll_lines
                .saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.editor_scroll_lines = self.editor_scroll_lines.saturating_add(delta as usize).min(500);
        }
    }

    // ---- Real Publishing Interop & Project Save/Load ----

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let json = serialize_project_json(self);
        let bytes = json.as_bytes();
        let ts = now_ms();
        if let Err(e) = fs.write_file(DEFAULT_PROJECT_PATH, bytes) {
            self.sem_log
                .log_error(ts, 18, "project.save", DEFAULT_PROJECT_PATH, &e);
            return Err(e);
        }
        self.dirty = false;
        self.status = format!(
            "Saved {} ({} B)",
            DEFAULT_PROJECT_PATH,
            format_commas(bytes.len())
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "project.save",
            DEFAULT_PROJECT_PATH,
            &format!("{}B {} scenes", bytes.len(), self.scenes.len()),
        );
        Ok(bytes.len())
    }

    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let ts = now_ms();
        let raw = match fs.read_file(DEFAULT_PROJECT_PATH, 4 * 1024 * 1024) {
            Ok(r) => r,
            Err(e) => {
                self.sem_log
                    .log_error(ts, 19, "project.load", DEFAULT_PROJECT_PATH, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&raw) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 in project JSON");
                self.sem_log
                    .log_error(ts, 19, "project.load", DEFAULT_PROJECT_PATH, &err);
                return Err(err);
            }
        };
        let parsed = match parse_project_json(text) {
            Ok(p) => p,
            Err(e) => {
                self.sem_log
                    .log_error(ts, 19, "project.load", DEFAULT_PROJECT_PATH, &e);
                return Err(e);
            }
        };
        self.push_undo();
        self.title = parsed.title;
        self.author = parsed.author;
        self.genre = parsed.genre;
        self.daily_goal = parsed.daily_goal;
        self.editor_theme = parsed.editor_theme;
        self.chapters = parsed.chapters;
        self.scenes = parsed.scenes;
        self.cards = parsed.cards;
        self.active_scene_id = parsed.active_scene_id;
        self.active_card_id = parsed.active_card_id;
        self.next_scene_id = self.scenes.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        self.next_card_id = self.cards.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        self.editor_scroll_lines = 0;
        self.clamp_indices();
        self.ensure_active_scene_visible();
        self.dirty = false;
        self.status = format!(
            "Loaded {} ({} scenes, {} cards)",
            DEFAULT_PROJECT_PATH,
            self.scenes.len(),
            self.cards.len()
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "project.load",
            DEFAULT_PROJECT_PATH,
            &format!("{} scenes {} cards", self.scenes.len(), self.cards.len()),
        );
        Ok(())
    }

    pub fn export_epub_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let bytes = build_epub_bytes(self);
        let ts = now_ms();
        if let Err(e) = fs.write_file(DEFAULT_EPUB_PATH, &bytes) {
            self.sem_log
                .log_error(ts, 20, "export.epub", DEFAULT_EPUB_PATH, &e);
            return Err(e);
        }
        self.status = format!(
            "Exported EPUB 3 e-book -> {} ({} B)",
            DEFAULT_EPUB_PATH,
            format_commas(bytes.len())
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.epub",
            DEFAULT_EPUB_PATH,
            &format!("{}B {} scenes", bytes.len(), self.scenes.len()),
        );
        Ok(bytes.len())
    }

    pub fn export_markdown_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let md = build_markdown(self);
        let bytes = md.as_bytes();
        let ts = now_ms();
        if let Err(e) = fs.write_file(DEFAULT_MD_PATH, bytes) {
            self.sem_log
                .log_error(ts, 21, "export.md", DEFAULT_MD_PATH, &e);
            return Err(e);
        }
        self.status = format!(
            "Exported Manuscript MD -> {} ({} B)",
            DEFAULT_MD_PATH,
            format_commas(bytes.len())
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.md",
            DEFAULT_MD_PATH,
            &format!("{}B", bytes.len()),
        );
        Ok(bytes.len())
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let bytes = build_pdf_bytes(self);
        let ts = now_ms();
        if let Err(e) = fs.write_file(DEFAULT_PDF_PATH, &bytes) {
            self.sem_log
                .log_error(ts, 22, "export.pdf", DEFAULT_PDF_PATH, &e);
            return Err(e);
        }
        self.status = format!(
            "Exported Print A4 PDF 1.4 -> {} ({} B)",
            DEFAULT_PDF_PATH,
            format_commas(bytes.len())
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.pdf",
            DEFAULT_PDF_PATH,
            &format!("{}B", bytes.len()),
        );
        Ok(bytes.len())
    }
}
