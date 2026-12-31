//! KanbanFlow — Board document state engine: card CRUD, column moves, WIP checks,
//! priority ordering, subtask toggles, filters, 24-level undo/redo, and studio-io I/O.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

use crate::export::{
    export_csv, export_markdown, export_pdf, parse_kanban_json, serialize_kanban_json,
    DEFAULT_CSV_PATH, DEFAULT_JSON_PATH, DEFAULT_MD_PATH, DEFAULT_PDF_PATH,
};
use crate::model::{
    compute_metrics, sanitize_story_points, showcase_cards, Card, Column, FocusField, Priority,
    PriorityFilter, SprintMetrics, Subtask, Tag, TagFilter, COLUMN_COUNT,
    SHOWCASE_BOARD_NAME, SHOWCASE_INITIAL_CARD_ID, SHOWCASE_NEXT_ID, SUBTASK_COUNT,
    WIP_LIMIT_DEFAULT,
};

pub const MAX_UNDO: usize = 24;
pub const MAX_VISIBLE_PER_COL: usize = 4;
pub const MAX_CARDS: usize = 64;
pub const WIP_LIMIT_MIN: usize = 1;
pub const WIP_LIMIT_MAX: usize = 20;

/// Monotonic millisecond clock usable on both FreeModOS (`target_os = "none"`) and host tests.
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone)]
struct BoardSnapshot {
    board_name: String,
    wip_limit: usize,
    next_id: u32,
    cards: Vec<Card>,
    selected_card_id: Option<u32>,
}

pub struct BoardDocument {
    pub board_name: String,
    pub wip_limit: usize,
    pub next_id: u32,
    pub cards: Vec<Card>,
    pub selected_card_id: Option<u32>,
    pub search_query: String,
    pub priority_filter: PriorityFilter,
    pub tag_filter: TagFilter,
    pub col_scroll: [usize; COLUMN_COUNT],
    pub focus: FocusField,
    pub json_path: String,
    undo_stack: Vec<BoardSnapshot>,
    redo_stack: Vec<BoardSnapshot>,
    pub dirty: bool,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl BoardDocument {
    pub fn new() -> Self {
        let cards = showcase_cards();
        let mut sem_log = SemanticLogger::new("kanbanflow");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "kanbanflow",
            "board=FreeModOS v0.8 Launch Sprint cards=10 wip=3",
        );
        let mut doc = Self {
            board_name: String::from(SHOWCASE_BOARD_NAME),
            wip_limit: WIP_LIMIT_DEFAULT,
            next_id: SHOWCASE_NEXT_ID,
            cards,
            selected_card_id: Some(SHOWCASE_INITIAL_CARD_ID),
            search_query: String::new(),
            priority_filter: PriorityFilter::All,
            tag_filter: TagFilter::All,
            col_scroll: [0; COLUMN_COUNT],
            focus: FocusField::None,
            json_path: String::from(DEFAULT_JSON_PATH),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            dirty: false,
            status: String::from(
                "Loaded FreeModOS v0.8 Launch Sprint (10 cards, 42 pts, In Progress WIP 3/3)",
            ),
            sem_log,
        };
        doc.ensure_selected_visible();
        doc
    }

    fn snapshot(&self) -> BoardSnapshot {
        BoardSnapshot {
            board_name: self.board_name.clone(),
            wip_limit: self.wip_limit,
            next_id: self.next_id,
            cards: self.cards.clone(),
            selected_card_id: self.selected_card_id,
        }
    }

    fn restore(&mut self, snap: BoardSnapshot) {
        self.board_name = snap.board_name;
        self.wip_limit = snap.wip_limit;
        self.next_id = snap.next_id;
        self.cards = snap.cards;
        self.selected_card_id = snap.selected_card_id;
        self.clamp_all_scrolls();
        self.ensure_selected_visible();
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.redo_stack.clear();
        self.dirty = true;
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
        self.redo_stack.push(self.snapshot());
        self.restore(prev);
        self.dirty = true;
        self.status = format!("Undo ({} steps remaining)", self.undo_stack.len());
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
        self.undo_stack.push(self.snapshot());
        self.restore(next);
        self.dirty = true;
        self.status = format!("Redo ({} steps remaining)", self.redo_stack.len());
        true
    }

    pub fn selected_index(&self) -> Option<usize> {
        let id = self.selected_card_id?;
        self.cards.iter().position(|c| c.id == id)
    }

    pub fn selected_card(&self) -> Option<&Card> {
        self.selected_index().and_then(|i| self.cards.get(i))
    }

    pub fn selected_card_mut(&mut self) -> Option<&mut Card> {
        let idx = self.selected_index()?;
        self.cards.get_mut(idx)
    }

    /// Return card IDs in `col` that match active Search, Priority, and Tag filters.
    pub fn filtered_ids_in_col(&self, col: Column) -> Vec<u32> {
        self.cards
            .iter()
            .filter(|c| {
                c.column == col
                    && c.matches_filters(&self.search_query, self.priority_filter, self.tag_filter)
            })
            .map(|c| c.id)
            .collect()
    }

    /// Return visible slice of card IDs (up to `MAX_VISIBLE_PER_COL`) for `col`.
    pub fn visible_ids_in_col(&self, col: Column) -> Vec<u32> {
        let all = self.filtered_ids_in_col(col);
        let ci = col.index();
        let max_scroll = all.len().saturating_sub(MAX_VISIBLE_PER_COL);
        let scroll = self.col_scroll[ci].min(max_scroll);
        let end = (scroll + MAX_VISIBLE_PER_COL).min(all.len());
        all[scroll..end].to_vec()
    }

    pub fn card_by_id(&self, id: u32) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }

    pub fn total_visible_cards(&self) -> usize {
        self.cards
            .iter()
            .filter(|c| {
                c.matches_filters(&self.search_query, self.priority_filter, self.tag_filter)
            })
            .count()
    }

    pub fn metrics(&self) -> SprintMetrics {
        compute_metrics(&self.cards, self.total_visible_cards(), self.wip_limit)
    }

    pub fn clamp_all_scrolls(&mut self) {
        for col in Column::ALL {
            let ci = col.index();
            let count = self.filtered_ids_in_col(col).len();
            let max_scroll = count.saturating_sub(MAX_VISIBLE_PER_COL);
            if self.col_scroll[ci] > max_scroll {
                self.col_scroll[ci] = max_scroll;
            }
        }
    }

    pub fn ensure_selected_visible(&mut self) {
        let Some(sel_id) = self.selected_card_id else {
            return;
        };
        let Some(col) = self.card_by_id(sel_id).map(|c| c.column) else {
            return;
        };
        let ids = self.filtered_ids_in_col(col);
        let ci = col.index();
        if let Some(pos) = ids.iter().position(|&id| id == sel_id) {
            if pos < self.col_scroll[ci] {
                self.col_scroll[ci] = pos;
            } else if pos >= self.col_scroll[ci] + MAX_VISIBLE_PER_COL {
                self.col_scroll[ci] = pos + 1 - MAX_VISIBLE_PER_COL;
            }
        }
        self.clamp_all_scrolls();
    }

    pub fn scroll_column(&mut self, col: Column, delta: i32) {
        let ci = col.index();
        let count = self.filtered_ids_in_col(col).len();
        let max_scroll = count.saturating_sub(MAX_VISIBLE_PER_COL);
        let cur = self.col_scroll[ci] as i32;
        self.col_scroll[ci] = (cur + delta).clamp(0, max_scroll as i32) as usize;
    }

    pub fn select_card(&mut self, id: u32) -> bool {
        if let Some(card) = self.card_by_id(id) {
            let key = card.key.clone();
            let col_name = card.column.name();
            self.selected_card_id = Some(id);
            self.ensure_selected_visible();
            self.status = format!("Selected {key} ({col_name})");
            true
        } else {
            false
        }
    }

    pub fn select_prev_in_column(&mut self) {
        let Some(sel_id) = self.selected_card_id else {
            return;
        };
        let Some(col) = self.card_by_id(sel_id).map(|c| c.column) else {
            return;
        };
        let ids = self.filtered_ids_in_col(col);
        if let Some(pos) = ids.iter().position(|&id| id == sel_id) {
            if pos > 0 {
                self.select_card(ids[pos - 1]);
            }
        }
    }

    pub fn select_next_in_column(&mut self) {
        let Some(sel_id) = self.selected_card_id else {
            return;
        };
        let Some(col) = self.card_by_id(sel_id).map(|c| c.column) else {
            return;
        };
        let ids = self.filtered_ids_in_col(col);
        if let Some(pos) = ids.iter().position(|&id| id == sel_id) {
            if pos + 1 < ids.len() {
                self.select_card(ids[pos + 1]);
            }
        }
    }

    pub fn select_adjacent_column(&mut self, dir: i32) {
        let start_col = self
            .selected_card()
            .map(|c| c.column.index() as i32)
            .unwrap_or(0);
        let mut target = start_col + dir;
        while (0..COLUMN_COUNT as i32).contains(&target) {
            let ids = self.filtered_ids_in_col(Column::from_index(target as usize));
            if let Some(&first_id) = ids.first() {
                self.select_card(first_id);
                return;
            }
            target += dir;
        }
    }

    // ========================================================================
    // Card CRUD & Column/Order Moves
    // ========================================================================

    pub fn add_card_in_column(&mut self, col: Column) -> Option<u32> {
        if self.cards.len() >= MAX_CARDS {
            self.status = format!("Card limit reached ({MAX_CARDS})");
            self.sem_log.log_error(
                now_ms(),
                NID_APP_CTL,
                "card.add",
                col.name(),
                "card limit reached",
            );
            return None;
        }
        self.push_undo();
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let key = format!("FM-{id}");
        let card = Card {
            id,
            key: key.clone(),
            column: col,
            title: format!("New sprint task {key}"),
            assignee: String::from("Alex Chen"),
            due_date: String::from("2026-12-31"),
            description: String::from("Describe implementation goals and acceptance checks."),
            priority: Priority::P2,
            tag: Tag::Feature,
            points: 3,
            subtasks: [
                Subtask::new("Draft technical spec", false),
                Subtask::new("Implement core logic", false),
                Subtask::new("Add unit & UI tests", false),
            ],
        };
        self.cards.push(card);
        self.selected_card_id = Some(id);
        self.ensure_selected_visible();
        self.update_status_with_wip(&format!("Added {key} to {}", col.name()), col);
        Some(id)
    }

    pub fn add_card(&mut self) -> Option<u32> {
        let target_col = self
            .selected_card()
            .map(|c| c.column)
            .unwrap_or(Column::Backlog);
        self.add_card_in_column(target_col)
    }

    pub fn duplicate_selected(&mut self) -> Option<u32> {
        if self.cards.len() >= MAX_CARDS {
            self.status = format!("Card limit reached ({MAX_CARDS})");
            self.sem_log.log_error(
                now_ms(),
                NID_APP_CTL,
                "card.dup",
                "board",
                "card limit reached",
            );
            return None;
        }
        let idx = self.selected_index()?;
        self.push_undo();
        let mut cloned = self.cards[idx].clone();
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let col = cloned.column;
        cloned.id = id;
        cloned.key = format!("FM-{id}");
        if !cloned.title.ends_with(" (Copy)") {
            cloned.title.push_str(" (Copy)");
        }
        let key = cloned.key.clone();
        self.cards.insert(idx + 1, cloned);
        self.selected_card_id = Some(id);
        self.ensure_selected_visible();
        self.update_status_with_wip(&format!("Duplicated as {key}"), col);
        Some(id)
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            self.status = String::from("No card selected");
            return false;
        };
        self.push_undo();
        let removed = self.cards.remove(idx);
        let same_col = self.filtered_ids_in_col(removed.column);
        self.selected_card_id = same_col
            .first()
            .copied()
            .or_else(|| self.cards.first().map(|c| c.id));
        self.clamp_all_scrolls();
        self.ensure_selected_visible();
        self.status = format!("Deleted {}", removed.key);
        true
    }

    pub fn move_selected_left(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        let Some(prev_col) = self.cards[idx].column.prev() else {
            self.status = String::from("Card is already in Backlog");
            return false;
        };
        self.push_undo();
        let key = self.cards[idx].key.clone();
        self.cards[idx].column = prev_col;
        self.ensure_selected_visible();
        self.update_status_with_wip(&format!("Moved {key} -> {}", prev_col.name()), prev_col);
        true
    }

    pub fn move_selected_right(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        let Some(next_col) = self.cards[idx].column.next() else {
            self.status = String::from("Card is already in Done");
            return false;
        };
        self.push_undo();
        let key = self.cards[idx].key.clone();
        self.cards[idx].column = next_col;
        self.ensure_selected_visible();
        self.update_status_with_wip(&format!("Moved {key} -> {}", next_col.name()), next_col);
        true
    }

    pub fn move_selected_up(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        let col = self.cards[idx].column;
        let prev_idx = (0..idx).rev().find(|&i| {
            self.cards[i].column == col
                && self.cards[i].matches_filters(
                    &self.search_query,
                    self.priority_filter,
                    self.tag_filter,
                )
        });
        let Some(swap_with) = prev_idx else {
            self.status = String::from("Card is already at top of column");
            return false;
        };
        self.push_undo();
        self.cards.swap(idx, swap_with);
        let key = self.cards[swap_with].key.clone();
        self.ensure_selected_visible();
        self.status = format!("Moved {key} up in {}", col.name());
        true
    }

    pub fn move_selected_down(&mut self) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        let col = self.cards[idx].column;
        let next_idx = ((idx + 1)..self.cards.len()).find(|&i| {
            self.cards[i].column == col
                && self.cards[i].matches_filters(
                    &self.search_query,
                    self.priority_filter,
                    self.tag_filter,
                )
        });
        let Some(swap_with) = next_idx else {
            self.status = String::from("Card is already at bottom of column");
            return false;
        };
        self.push_undo();
        self.cards.swap(idx, swap_with);
        let key = self.cards[swap_with].key.clone();
        self.ensure_selected_visible();
        self.status = format!("Moved {key} down in {}", col.name());
        true
    }

    pub fn move_selected_to_column(&mut self, target_col: Column) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.cards[idx].column == target_col {
            let key = self.cards[idx].key.clone();
            self.status = format!("{key} already in {}", target_col.name());
            return true;
        }
        self.push_undo();
        let key = self.cards[idx].key.clone();
        self.cards[idx].column = target_col;
        self.ensure_selected_visible();
        self.update_status_with_wip(&format!("Moved {key} -> {}", target_col.name()), target_col);
        true
    }

    pub fn select_card_by_key(&mut self, token: &str) -> bool {
        let t = token.trim();
        if t.is_empty() {
            return false;
        }
        if let Ok(id) = t.parse::<u32>() {
            return self.select_card(id);
        }
        if let Some(id) = self
            .cards
            .iter()
            .find(|c| c.key.eq_ignore_ascii_case(t))
            .map(|c| c.id)
        {
            return self.select_card(id);
        }
        false
    }

    pub fn set_wip_limit(&mut self, limit: usize) -> bool {
        let clamped = limit.clamp(WIP_LIMIT_MIN, WIP_LIMIT_MAX);
        if self.wip_limit != clamped {
            self.push_undo();
            self.wip_limit = clamped;
        }
        let m = self.metrics();
        if m.wip_exceeded {
            self.status = format!(
                "WIP limit set to {} — WARNING: In Progress {}/{} exceeded!",
                self.wip_limit, m.in_progress_count, self.wip_limit
            );
        } else {
            self.status = format!(
                "WIP limit set to {} (In Progress {}/{})",
                self.wip_limit, m.in_progress_count, self.wip_limit
            );
        }
        true
    }

    pub fn rename_board(&mut self, name: &str) -> bool {
        let clean = name.trim();
        if clean.is_empty() {
            return false;
        }
        self.push_undo();
        self.board_name = String::from(clean);
        self.status = format!("Board renamed to '{}'", self.board_name);
        true
    }

    pub fn set_subtask_done(&mut self, sub_idx: usize, done: bool) -> bool {
        if sub_idx >= SUBTASK_COUNT {
            return false;
        }
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.cards[idx].subtasks[sub_idx].done == done {
            return true;
        }
        self.push_undo();
        self.cards[idx].subtasks[sub_idx].done = done;
        let done_cnt = self.cards[idx].subtasks_done();
        let key = self.cards[idx].key.clone();
        self.status = format!(
            "{key} subtask {} {} ({done_cnt}/{SUBTASK_COUNT})",
            sub_idx + 1,
            if done { "checked" } else { "unchecked" }
        );
        true
    }

    fn update_status_with_wip(&mut self, base: &str, touched_col: Column) {
        if touched_col == Column::InProgress {
            let m = self.metrics();
            if m.wip_exceeded {
                self.status = format!(
                    "{base} — WARNING: In Progress WIP limit exceeded ({}/{})!",
                    m.in_progress_count, m.wip_limit
                );
                return;
            }
        }
        self.status = String::from(base);
    }

    // ========================================================================
    // Inspector Mutations
    // ========================================================================

    pub fn set_selected_priority(&mut self, pri: Priority) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.cards[idx].priority == pri {
            return true;
        }
        self.push_undo();
        self.cards[idx].priority = pri;
        let key = self.cards[idx].key.clone();
        self.status = format!("{key} priority -> {}", pri.label());
        true
    }

    pub fn set_selected_tag(&mut self, tag: Tag) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        if self.cards[idx].tag == tag {
            return true;
        }
        self.push_undo();
        self.cards[idx].tag = tag;
        let key = self.cards[idx].key.clone();
        self.status = format!("{key} tag -> {}", tag.name());
        true
    }

    pub fn set_selected_points(&mut self, pts: u8) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        let pts = sanitize_story_points(pts);
        if self.cards[idx].points == pts {
            return true;
        }
        self.push_undo();
        self.cards[idx].points = pts;
        let key = self.cards[idx].key.clone();
        self.status = format!("{key} story points -> {pts}");
        true
    }

    pub fn toggle_subtask(&mut self, sub_idx: usize) -> bool {
        if sub_idx >= SUBTASK_COUNT {
            return false;
        }
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        let st = &mut self.cards[idx].subtasks[sub_idx];
        st.done = !st.done;
        let done = st.done;
        let done_cnt = self.cards[idx].subtasks_done();
        let key = self.cards[idx].key.clone();
        self.status = format!(
            "{key} subtask {} {} ({done_cnt}/{SUBTASK_COUNT})",
            sub_idx + 1,
            if done { "checked" } else { "unchecked" }
        );
        true
    }

    pub fn set_subtask_title(&mut self, sub_idx: usize, title: &str) -> bool {
        if sub_idx >= SUBTASK_COUNT {
            return false;
        }
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.cards[idx].subtasks[sub_idx].title = String::from(title.trim());
        let key = self.cards[idx].key.clone();
        self.status = format!("Updated {key} subtask {}", sub_idx + 1);
        true
    }

    pub fn set_selected_title(&mut self, val: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.cards[idx].title = String::from(val.trim());
        let key = self.cards[idx].key.clone();
        self.status = format!("Updated {key} title");
        true
    }

    pub fn set_selected_assignee(&mut self, val: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.cards[idx].assignee = String::from(val.trim());
        let key = self.cards[idx].key.clone();
        self.status = format!("Updated {key} assignee");
        true
    }

    pub fn set_selected_due_date(&mut self, val: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.cards[idx].due_date = String::from(val.trim());
        let key = self.cards[idx].key.clone();
        self.status = format!("Updated {key} due date");
        true
    }

    pub fn set_selected_description(&mut self, val: &str) -> bool {
        let Some(idx) = self.selected_index() else {
            return false;
        };
        self.push_undo();
        self.cards[idx].description = String::from(val.trim());
        let key = self.cards[idx].key.clone();
        self.status = format!("Updated {key} notes");
        true
    }

    // ========================================================================
    // Filters & Reset
    // ========================================================================

    pub fn set_search(&mut self, query: &str) {
        self.search_query = String::from(query);
        self.col_scroll = [0; COLUMN_COUNT];
        self.ensure_visible_selection_after_filter();
        let vis = self.total_visible_cards();
        self.status = if self.search_query.trim().is_empty() {
            format!("Search cleared ({vis} cards)")
        } else {
            format!("Filter '{}': {vis} matching cards", self.search_query.trim())
        };
    }

    pub fn set_priority_filter(&mut self, f: PriorityFilter) {
        self.priority_filter = f;
        self.col_scroll = [0; COLUMN_COUNT];
        self.ensure_visible_selection_after_filter();
        let vis = self.total_visible_cards();
        self.status = format!("Priority filter: {} ({vis} visible)", f.label());
    }

    pub fn set_tag_filter(&mut self, f: TagFilter) {
        self.tag_filter = f;
        self.col_scroll = [0; COLUMN_COUNT];
        self.ensure_visible_selection_after_filter();
        let vis = self.total_visible_cards();
        self.status = format!("Tag filter: {} ({vis} visible)", f.label());
    }

    pub fn reset_filters(&mut self) {
        self.search_query.clear();
        self.priority_filter = PriorityFilter::All;
        self.tag_filter = TagFilter::All;
        self.col_scroll = [0; COLUMN_COUNT];
        self.ensure_selected_visible();
        self.status = format!("Filters reset ({} cards)", self.cards.len());
    }

    pub fn has_active_filter(&self) -> bool {
        !self.search_query.trim().is_empty()
            || self.priority_filter != PriorityFilter::All
            || self.tag_filter != TagFilter::All
    }

    pub fn ensure_visible_selection_after_filter(&mut self) {
        let sel_visible = self
            .selected_card()
            .map(|c| c.matches_filters(&self.search_query, self.priority_filter, self.tag_filter))
            .unwrap_or(false);
        if !sel_visible {
            for col in Column::ALL {
                if let Some(&first_id) = self.filtered_ids_in_col(col).first() {
                    self.selected_card_id = Some(first_id);
                    break;
                }
            }
        }
        self.ensure_selected_visible();
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        self.board_name = String::from(SHOWCASE_BOARD_NAME);
        self.wip_limit = WIP_LIMIT_DEFAULT;
        self.next_id = SHOWCASE_NEXT_ID;
        self.cards = showcase_cards();
        self.selected_card_id = Some(SHOWCASE_INITIAL_CARD_ID);
        self.search_query.clear();
        self.priority_filter = PriorityFilter::All;
        self.tag_filter = TagFilter::All;
        self.col_scroll = [0; COLUMN_COUNT];
        self.focus = FocusField::None;
        self.dirty = false;
        self.status = String::from("Reloaded FreeModOS v0.8 Launch Sprint showcase (10 cards)");
    }

    // ========================================================================
    // Industry Exports & `.kanban.json` Persistence via `studio-io`
    // ========================================================================

    #[cfg(test)]
    pub fn save_json_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        self.save_json_to_fs_as(fs, LogActor::App)
    }

    pub fn save_json_to_fs_as(
        &mut self,
        fs: &mut dyn FsBackend,
        actor: LogActor,
    ) -> Result<usize, String> {
        let path = if self.json_path.trim().is_empty() {
            String::from(DEFAULT_JSON_PATH)
        } else {
            self.json_path.clone()
        };
        let payload = serialize_kanban_json(
            &self.board_name,
            self.wip_limit,
            self.next_id,
            self.selected_card_id,
            &self.cards,
        );
        match fs.write_file(&path, payload.as_bytes()) {
            Ok(()) => {
                self.dirty = false;
                self.status = format!("Saved {} ({} bytes)", path, payload.len());
                self.sem_log.log_file(
                    now_ms(),
                    actor,
                    "file.save_json",
                    &path,
                    &format!("{} cards, {}B", self.cards.len(), payload.len()),
                );
                Ok(payload.len())
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "file.save_json", &path, &e);
                Err(e)
            }
        }
    }

    #[cfg(test)]
    pub fn load_json_from_fs(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        self.load_json_from_fs_as(fs, LogActor::App)
    }

    pub fn load_json_from_fs_as(
        &mut self,
        fs: &dyn FsBackend,
        actor: LogActor,
    ) -> Result<usize, String> {
        let path = if self.json_path.trim().is_empty() {
            String::from(DEFAULT_JSON_PATH)
        } else {
            self.json_path.clone()
        };
        let bytes = match fs.read_file(&path, 512 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "file.load_json", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 JSON");
                self.sem_log.log_error(now_ms(), 0, "file.load_json", &path, &err);
                return Err(err);
            }
        };
        let parsed = match parse_kanban_json(text) {
            Ok(p) => p,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "file.load_json", &path, &e);
                return Err(e);
            }
        };
        self.push_undo();
        self.board_name = parsed.board_name;
        self.wip_limit = parsed.wip_limit;
        self.next_id = parsed.next_id;
        self.cards = parsed.cards;
        self.selected_card_id = parsed
            .selected_card_id
            .filter(|id| self.cards.iter().any(|c| c.id == *id))
            .or_else(|| self.cards.first().map(|c| c.id));
        self.col_scroll = [0; COLUMN_COUNT];
        self.ensure_selected_visible();
        self.dirty = false;
        let count = self.cards.len();
        self.status = format!("Loaded {} ({count} cards)", path);
        self.sem_log.log_file(
            now_ms(),
            actor,
            "file.load_json",
            &path,
            &format!("{count} cards"),
        );
        Ok(count)
    }

    #[cfg(test)]
    pub fn export_markdown_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        self.export_markdown_to_fs_as(fs, LogActor::App)
    }

    pub fn export_markdown_to_fs_as(
        &mut self,
        fs: &mut dyn FsBackend,
        actor: LogActor,
    ) -> Result<usize, String> {
        let md = export_markdown(&self.board_name, self.wip_limit, &self.cards);
        match fs.write_file(DEFAULT_MD_PATH, md.as_bytes()) {
            Ok(()) => {
                self.status = format!("Exported {} ({} bytes)", DEFAULT_MD_PATH, md.len());
                self.sem_log.log_file(
                    now_ms(),
                    actor,
                    "export.md",
                    DEFAULT_MD_PATH,
                    &format!("{}B", md.len()),
                );
                Ok(md.len())
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.md", DEFAULT_MD_PATH, &e);
                Err(e)
            }
        }
    }

    #[cfg(test)]
    pub fn export_csv_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        self.export_csv_to_fs_as(fs, LogActor::App)
    }

    pub fn export_csv_to_fs_as(
        &mut self,
        fs: &mut dyn FsBackend,
        actor: LogActor,
    ) -> Result<usize, String> {
        let csv = export_csv(&self.cards);
        match fs.write_file(DEFAULT_CSV_PATH, csv.as_bytes()) {
            Ok(()) => {
                self.status = format!("Exported {} ({} bytes)", DEFAULT_CSV_PATH, csv.len());
                self.sem_log.log_file(
                    now_ms(),
                    actor,
                    "export.csv",
                    DEFAULT_CSV_PATH,
                    &format!("{}B", csv.len()),
                );
                Ok(csv.len())
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.csv", DEFAULT_CSV_PATH, &e);
                Err(e)
            }
        }
    }

    #[cfg(test)]
    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        self.export_pdf_to_fs_as(fs, LogActor::App)
    }

    pub fn export_pdf_to_fs_as(
        &mut self,
        fs: &mut dyn FsBackend,
        actor: LogActor,
    ) -> Result<usize, String> {
        let pdf = export_pdf(&self.board_name, self.wip_limit, &self.cards);
        match fs.write_file(DEFAULT_PDF_PATH, &pdf) {
            Ok(()) => {
                self.status = format!("Exported {} ({} bytes)", DEFAULT_PDF_PATH, pdf.len());
                self.sem_log.log_file(
                    now_ms(),
                    actor,
                    "export.pdf",
                    DEFAULT_PDF_PATH,
                    &format!("{}B", pdf.len()),
                );
                Ok(pdf.len())
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.pdf", DEFAULT_PDF_PATH, &e);
                Err(e)
            }
        }
    }
}
