#![cfg_attr(not(target_os = "none"), allow(dead_code))]
//! Pure core logic for ClipTray: clipboard history storage, search/filtering,
//! pinning, auto-categorization, text transforms, line wrapping, and persistence.
//! Compiles on both host (`std` tests) and bare-metal FreeModOS (`no_std + alloc`).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use app_semantic::SemanticLogger;

pub const MAX_HISTORY_ITEMS: usize = 200;
pub const MAX_CLIP_BYTES: usize = 64 * 1024;
pub const STORAGE_MAGIC: &str = "CLIPTRAY1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipKind {
    Code,
    Url,
    Command,
    Text,
}

impl ClipKind {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Code => "CODE",
            Self::Url => "URL",
            Self::Command => "CMD",
            Self::Text => "TEXT",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Code => "Code / Data",
            Self::Url => "Link / URL",
            Self::Command => "Shell Command",
            Self::Text => "Plain Text",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterTab {
    All,
    Pinned,
    Code,
    Urls,
    Commands,
    Text,
}

impl FilterTab {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Pinned,
        Self::Code,
        Self::Urls,
        Self::Commands,
        Self::Text,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Pinned => "Pinned",
            Self::Code => "Code",
            Self::Urls => "URLs",
            Self::Commands => "Cmds",
            Self::Text => "Text",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::All => Self::Pinned,
            Self::Pinned => Self::Code,
            Self::Code => Self::Urls,
            Self::Urls => Self::Commands,
            Self::Commands => Self::Text,
            Self::Text => Self::All,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::All => Self::Text,
            Self::Pinned => Self::All,
            Self::Code => Self::Pinned,
            Self::Urls => Self::Code,
            Self::Commands => Self::Urls,
            Self::Text => Self::Commands,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    Recent,
    PinnedFirst,
    MostUsed,
}

impl SortMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Recent => "Sort: Recent",
            Self::PinnedFirst => "Sort: Pinned 1st",
            Self::MostUsed => "Sort: Most Used",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Recent => Self::PinnedFirst,
            Self::PinnedFirst => Self::MostUsed,
            Self::MostUsed => Self::Recent,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransformKind {
    Trim,
    Upper,
    Lower,
    SingleLine,
}

impl TransformKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Trim => "Trim",
            Self::Upper => "UPPER",
            Self::Lower => "lower",
            Self::SingleLine => "1-Line",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Neutral,
    Success,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipItem {
    pub id: u64,
    pub text: String,
    pub kind: ClipKind,
    pub pinned: bool,
    pub updated_seq: u64,
    pub use_count: u32,
    pub hash: u64,
}

impl ClipItem {
    pub fn new(id: u64, text: String, pinned: bool, updated_seq: u64, use_count: u32) -> Self {
        let kind = classify_text(&text);
        let hash = fnv1a_64(text.as_bytes());
        Self {
            id,
            text,
            kind,
            pinned,
            updated_seq,
            use_count,
            hash,
        }
    }

    pub fn byte_len(&self) -> usize {
        self.text.len()
    }

    pub fn char_count(&self) -> usize {
        self.text.chars().count()
    }

    pub fn line_count(&self) -> usize {
        if self.text.is_empty() {
            0
        } else {
            self.text.lines().count().max(1)
        }
    }

    pub fn word_count(&self) -> usize {
        self.text.split_whitespace().count()
    }

    /// Collapses newlines and excess whitespace into a crisp single-line preview.
    pub fn one_line_preview(&self, max_chars: usize) -> String {
        let mut out = String::new();
        let mut count = 0usize;
        let mut prev_space = false;
        let mut truncated = false;
        for ch in self.text.trim().chars() {
            let mapped = match ch {
                '\n' | '\r' => {
                    if prev_space {
                        continue;
                    }
                    prev_space = true;
                    ' '
                }
                '\t' | ' ' => {
                    if prev_space {
                        continue;
                    }
                    prev_space = true;
                    ' '
                }
                c if c.is_control() => continue,
                c => {
                    prev_space = false;
                    c
                }
            };
            if count + 1 >= max_chars && max_chars >= 4 {
                truncated = true;
                break;
            }
            out.push(mapped);
            count += 1;
        }
        if truncated {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push_str("...");
        }
        if out.is_empty() {
            String::from("(empty whitespace)")
        } else {
            out
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposeState {
    pub editing_id: Option<u64>,
    pub buffer: String,
    pub pin_on_save: bool,
}

#[derive(Debug, Clone)]
pub struct ClipTrayEngine {
    pub items: Vec<ClipItem>,
    pub next_id: u64,
    pub seq_clock: u64,
    pub filter: FilterTab,
    pub sort: SortMode,
    pub query: String,
    pub search_focused: bool,
    pub selected_id: Option<u64>,
    pub list_scroll: usize,
    pub preview_scroll: usize,
    pub poll_enabled: bool,
    pub confirm_clear: bool,
    pub active_clip_hash: Option<u64>,
    pub clipboard_seq: u32,
    pub dirty: bool,
    pub saved_ok: bool,
    pub status_msg: String,
    pub status_tone: StatusTone,
    pub compose: Option<ComposeState>,
    pub sem_log: SemanticLogger,
}

impl Default for ClipTrayEngine {
    fn default() -> Self {
        Self::new_with_samples()
    }
}

impl ClipTrayEngine {
    pub fn new_empty() -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
            seq_clock: 1,
            filter: FilterTab::All,
            sort: SortMode::PinnedFirst,
            query: String::new(),
            search_focused: false,
            selected_id: None,
            list_scroll: 0,
            preview_scroll: 0,
            poll_enabled: true,
            confirm_clear: false,
            active_clip_hash: None,
            clipboard_seq: 0,
            dirty: false,
            saved_ok: true,
            status_msg: String::from("Ready — monitoring FreeModOS clipboard"),
            status_tone: StatusTone::Neutral,
            compose: None,
            sem_log: SemanticLogger::new("cliptray"),
        }
    }

    pub fn new_with_samples() -> Self {
        let mut eng = Self::new_empty();
        let samples: [(&str, bool, u32); 10] = [
            (
                "pub fn clamp_i32(v: i32, lo: i32, hi: i32) -> i32 {\n    if v < lo { lo }\n    else if v > hi { hi }\n    else { v }\n}",
                true,
                7,
            ),
            (
                "cargo test && cargo build --release --target x86_64-unknown-none",
                true,
                5,
            ),
            (
                "https://freemodos.com/store/catalog",
                true,
                4,
            ),
            (
                "clip copy \"Hello from FreeModOS ClipTray!\"",
                false,
                3,
            ),
            (
                "{\n  \"app\": \"cliptray\",\n  \"version\": \"0.2.0\",\n  \"storage\": \"/home/.appdata/cliptray\",\n  \"pinned\": true\n}",
                false,
                2,
            ),
            (
                "https://doc.rust-lang.org/alloc/vec/struct.Vec.html",
                false,
                2,
            ),
            (
                "Release Checklist:\n1. Verify host cargo test suite\n2. Compile bare-metal x86_64 ELF\n3. Hybrid-sign .fmp package\n4. Confirm live QEMU screenshot",
                false,
                1,
            ),
            (
                "ls -la /home/.appdata/cliptray",
                false,
                1,
            ),
            (
                "Desktop Productivity Notes:\n- Instant substring search across all clips\n- Pinned snippets survive Clear History\n- One-click Trim, UPPER, lower, and 1-Line copy",
                false,
                1,
            ),
            (
                "SELECT id, name, category FROM packages\nWHERE verified = 1\nORDER BY updated_at DESC;",
                false,
                1,
            ),
        ];

        // Insert oldest-to-newest so item #0 gets the highest recency seq.
        for &(text, pinned, uses) in samples.iter().rev() {
            eng.seq_clock += 1;
            let id = eng.next_id;
            eng.next_id += 1;
            eng.items.push(ClipItem::new(
                id,
                String::from(text),
                pinned,
                eng.seq_clock,
                uses,
            ));
        }
        eng.ensure_valid_selection(7);
        eng.status_msg = String::from("Monitoring FreeModOS clipboard · 10 starter clips loaded");
        eng
    }

    pub fn set_status(&mut self, msg: impl Into<String>, tone: StatusTone) {
        self.status_msg = msg.into();
        self.status_tone = tone;
    }

    /// Captures a new clipboard string. Deduplicates exact matches by bumping recency,
    /// preserves pinned state, enforces MAX_HISTORY_ITEMS without evicting pinned items.
    /// Returns `Some(id)` if inserted or promoted, `None` if empty/too large.
    pub fn capture_clipboard(&mut self, raw: &str) -> Option<u64> {
        if raw.is_empty() || raw.len() > MAX_CLIP_BYTES {
            return None;
        }
        let hash = fnv1a_64(raw.as_bytes());
        self.active_clip_hash = Some(hash);
        self.seq_clock += 1;
        let seq = self.seq_clock;

        if let Some(existing) = self.items.iter_mut().find(|it| it.hash == hash && it.text == raw) {
            existing.updated_seq = seq;
            let id = existing.id;
            self.dirty = true;
            self.set_status(
                format!("Clipboard matched existing clip #{id} ({} B)", raw.len()),
                StatusTone::Neutral,
            );
            return Some(id);
        }

        let id = self.next_id;
        self.next_id += 1;
        let item = ClipItem::new(id, String::from(raw), false, seq, 1);
        self.items.push(item);
        self.evict_overflow();
        self.selected_id = Some(id);
        self.preview_scroll = 0;
        self.dirty = true;
        self.set_status(
            format!("Captured clipboard clip #{id} ({} B)", raw.len()),
            StatusTone::Success,
        );
        Some(id)
    }

    /// Adds a brand-new manual snippet (from Quick Compose) or updates an existing clip.
    pub fn save_composed(&mut self, text: &str, pin: bool, editing_id: Option<u64>) -> Option<u64> {
        if text.trim().is_empty() || text.len() > MAX_CLIP_BYTES {
            self.set_status("Snippet cannot be empty", StatusTone::Warning);
            return None;
        }
        self.seq_clock += 1;
        let seq = self.seq_clock;

        if let Some(eid) = editing_id {
            if let Some(it) = self.items.iter_mut().find(|x| x.id == eid) {
                it.text = String::from(text);
                it.kind = classify_text(&it.text);
                it.hash = fnv1a_64(it.text.as_bytes());
                it.pinned = pin;
                it.updated_seq = seq;
                self.selected_id = Some(eid);
                self.preview_scroll = 0;
                self.compose = None;
                self.dirty = true;
                if !self.filtered_ids().contains(&eid) {
                    self.filter = FilterTab::All;
                    self.query.clear();
                }
                self.set_status(format!("Updated clip #{eid}"), StatusTone::Success);
                return Some(eid);
            }
        }

        let hash = fnv1a_64(text.as_bytes());
        if let Some(existing) = self.items.iter_mut().find(|x| x.hash == hash && x.text == text) {
            existing.pinned |= pin;
            existing.updated_seq = seq;
            let id = existing.id;
            self.selected_id = Some(id);
            self.preview_scroll = 0;
            self.compose = None;
            self.dirty = true;
            if !self.filtered_ids().contains(&id) {
                self.filter = FilterTab::All;
                self.query.clear();
            }
            self.set_status(format!("Updated existing clip #{id}"), StatusTone::Success);
            return Some(id);
        }

        let id = self.next_id;
        self.next_id += 1;
        self.items
            .push(ClipItem::new(id, String::from(text), pin, seq, 1));
        self.evict_overflow();
        self.selected_id = Some(id);
        self.preview_scroll = 0;
        self.compose = None;
        self.dirty = true;
        if !self.filtered_ids().contains(&id) {
            self.filter = FilterTab::All;
            self.query.clear();
        }
        self.set_status(
            format!(
                "Saved {}clip #{id} ({} B)",
                if pin { "pinned " } else { "" },
                text.len()
            ),
            StatusTone::Success,
        );
        Some(id)
    }

    fn evict_overflow(&mut self) {
        while self.items.len() > MAX_HISTORY_ITEMS {
            // Evict the oldest unpinned clip; if all are pinned, evict oldest overall.
            let victim = self
                .items
                .iter()
                .enumerate()
                .filter(|(_, it)| !it.pinned)
                .min_by_key(|(_, it)| it.updated_seq)
                .map(|(idx, _)| idx)
                .or_else(|| {
                    self.items
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, it)| it.updated_seq)
                        .map(|(idx, _)| idx)
                });
            if let Some(idx) = victim {
                self.items.remove(idx);
            } else {
                break;
            }
        }
    }

    pub fn filtered_ids(&self) -> Vec<u64> {
        let needle = self.query.trim().to_ascii_lowercase();
        let mut matched: Vec<&ClipItem> = self
            .items
            .iter()
            .filter(|it| {
                let tab_ok = match self.filter {
                    FilterTab::All => true,
                    FilterTab::Pinned => it.pinned,
                    FilterTab::Code => it.kind == ClipKind::Code,
                    FilterTab::Urls => it.kind == ClipKind::Url,
                    FilterTab::Commands => it.kind == ClipKind::Command,
                    FilterTab::Text => it.kind == ClipKind::Text,
                };
                if !tab_ok {
                    return false;
                }
                if needle.is_empty() {
                    return true;
                }
                contains_ascii_ci(&it.text, &needle)
                    || contains_ascii_ci(it.kind.badge(), &needle)
            })
            .collect();

        match self.sort {
            SortMode::Recent => {
                matched.sort_by(|a, b| b.updated_seq.cmp(&a.updated_seq).then(b.id.cmp(&a.id)));
            }
            SortMode::PinnedFirst => {
                matched.sort_by(|a, b| {
                    b.pinned
                        .cmp(&a.pinned)
                        .then(b.updated_seq.cmp(&a.updated_seq))
                        .then(b.id.cmp(&a.id))
                });
            }
            SortMode::MostUsed => {
                matched.sort_by(|a, b| {
                    b.use_count
                        .cmp(&a.use_count)
                        .then(b.pinned.cmp(&a.pinned))
                        .then(b.updated_seq.cmp(&a.updated_seq))
                });
            }
        }

        matched.into_iter().map(|it| it.id).collect()
    }

    pub fn get(&self, id: u64) -> Option<&ClipItem> {
        self.items.iter().find(|it| it.id == id)
    }

    pub fn selected_item(&self) -> Option<&ClipItem> {
        self.selected_id.and_then(|id| self.get(id))
    }

    pub fn pinned_count(&self) -> usize {
        self.items.iter().filter(|it| it.pinned).count()
    }

    pub fn unpinned_count(&self) -> usize {
        self.items.iter().filter(|it| !it.pinned).count()
    }

    pub fn count_for_tab(&self, tab: FilterTab) -> usize {
        match tab {
            FilterTab::All => self.items.len(),
            FilterTab::Pinned => self.pinned_count(),
            FilterTab::Code => self.items.iter().filter(|i| i.kind == ClipKind::Code).count(),
            FilterTab::Urls => self.items.iter().filter(|i| i.kind == ClipKind::Url).count(),
            FilterTab::Commands => self.items.iter().filter(|i| i.kind == ClipKind::Command).count(),
            FilterTab::Text => self.items.iter().filter(|i| i.kind == ClipKind::Text).count(),
        }
    }

    pub fn ensure_valid_selection(&mut self, visible_rows: usize) {
        let ids = self.filtered_ids();
        if ids.is_empty() {
            self.selected_id = None;
            self.list_scroll = 0;
            self.preview_scroll = 0;
            return;
        }
        let pos = self
            .selected_id
            .and_then(|sel| ids.iter().position(|&id| id == sel))
            .unwrap_or(0);
        self.selected_id = Some(ids[pos]);
        let max_scroll = ids.len().saturating_sub(visible_rows);
        if self.list_scroll > max_scroll {
            self.list_scroll = max_scroll;
        }
        if pos < self.list_scroll {
            self.list_scroll = pos;
        } else if visible_rows > 0 && pos >= self.list_scroll + visible_rows {
            self.list_scroll = pos + 1 - visible_rows;
        }
    }

    pub fn select_by_id(&mut self, id: u64, visible_rows: usize) {
        if self.selected_id != Some(id) {
            self.selected_id = Some(id);
            self.preview_scroll = 0;
            self.confirm_clear = false;
        }
        self.ensure_valid_selection(visible_rows);
    }

    pub fn move_selection(&mut self, delta: i32, visible_rows: usize) {
        let ids = self.filtered_ids();
        if ids.is_empty() {
            self.selected_id = None;
            return;
        }
        let cur = self
            .selected_id
            .and_then(|sel| ids.iter().position(|&id| id == sel))
            .unwrap_or(0) as i32;
        let next = (cur + delta).clamp(0, (ids.len() as i32) - 1) as usize;
        self.selected_id = Some(ids[next]);
        self.preview_scroll = 0;
        self.confirm_clear = false;
        self.ensure_valid_selection(visible_rows);
    }

    pub fn scroll_list(&mut self, delta: i32, visible_rows: usize) {
        let count = self.filtered_ids().len();
        let max_scroll = count.saturating_sub(visible_rows) as i32;
        self.list_scroll = (self.list_scroll as i32 + delta).clamp(0, max_scroll) as usize;
    }

    pub fn set_filter(&mut self, tab: FilterTab, visible_rows: usize) {
        self.filter = tab;
        self.list_scroll = 0;
        self.preview_scroll = 0;
        self.confirm_clear = false;
        let ids = self.filtered_ids();
        self.selected_id = ids.first().copied();
        self.ensure_valid_selection(visible_rows);
        self.set_status(
            format!("Filter: {} ({} clip{})", tab.label(), ids.len(), plural_s(ids.len())),
            StatusTone::Neutral,
        );
    }

    pub fn cycle_sort(&mut self, visible_rows: usize) {
        self.sort = self.sort.next();
        self.confirm_clear = false;
        self.ensure_valid_selection(visible_rows);
        self.set_status(format!("Order changed — {}", self.sort.label()), StatusTone::Neutral);
    }

    pub fn set_sort(&mut self, mode: SortMode, visible_rows: usize) {
        self.sort = mode;
        self.confirm_clear = false;
        self.ensure_valid_selection(visible_rows);
        self.set_status(format!("Order changed — {}", self.sort.label()), StatusTone::Neutral);
    }

    pub fn set_query(&mut self, q: String, visible_rows: usize) {
        self.query = q;
        self.list_scroll = 0;
        self.preview_scroll = 0;
        self.confirm_clear = false;
        let ids = self.filtered_ids();
        if let Some(sel) = self.selected_id {
            if !ids.contains(&sel) {
                self.selected_id = ids.first().copied();
            }
        } else {
            self.selected_id = ids.first().copied();
        }
        self.ensure_valid_selection(visible_rows);
    }

    pub fn toggle_pin(&mut self, id: u64, visible_rows: usize) -> Option<bool> {
        let mut new_state = None;
        if let Some(it) = self.items.iter_mut().find(|x| x.id == id) {
            it.pinned = !it.pinned;
            new_state = Some(it.pinned);
        }
        if let Some(pinned) = new_state {
            self.dirty = true;
            self.confirm_clear = false;
            self.ensure_valid_selection(visible_rows);
            self.set_status(
                if pinned {
                    format!("Pinned clip #{id} — protected from Clear")
                } else {
                    format!("Unpinned clip #{id}")
                },
                StatusTone::Success,
            );
        }
        new_state
    }

    pub fn delete_item(&mut self, id: u64, visible_rows: usize) -> bool {
        let before = self.filtered_ids();
        let old_pos = before.iter().position(|&x| x == id);
        let Some(idx) = self.items.iter().position(|x| x.id == id) else {
            return false;
        };
        self.items.remove(idx);
        self.dirty = true;
        self.confirm_clear = false;
        self.preview_scroll = 0;
        let after = self.filtered_ids();
        if after.is_empty() {
            self.selected_id = None;
        } else if let Some(pos) = old_pos {
            self.selected_id = Some(after[pos.min(after.len() - 1)]);
        } else {
            self.selected_id = after.first().copied();
        }
        self.ensure_valid_selection(visible_rows);
        self.set_status(format!("Deleted clip #{id}"), StatusTone::Neutral);
        true
    }

    /// Two-step safe clear: first call arms confirmation, second removes all unpinned items.
    pub fn press_clear_history(&mut self, visible_rows: usize) -> usize {
        let removable = self.unpinned_count();
        if removable == 0 {
            self.confirm_clear = false;
            self.set_status(
                "No unpinned clips to clear (pinned snippets are kept)",
                StatusTone::Neutral,
            );
            return 0;
        }
        if !self.confirm_clear {
            self.confirm_clear = true;
            self.set_status(
                format!(
                    "Click Clear again to remove {removable} unpinned clip{} (pinned stay)",
                    plural_s(removable)
                ),
                StatusTone::Warning,
            );
            return 0;
        }
        self.items.retain(|it| it.pinned);
        self.confirm_clear = false;
        self.dirty = true;
        self.list_scroll = 0;
        self.preview_scroll = 0;
        self.ensure_valid_selection(visible_rows);
        self.set_status(
            format!(
                "Cleared {removable} unpinned clip{} ({} pinned preserved)",
                plural_s(removable),
                self.items.len()
            ),
            StatusTone::Success,
        );
        removable
    }

    /// Marks an item as copied/restored to the system clipboard.
    pub fn mark_restored(&mut self, id: u64, payload: &str, note: Option<&str>) {
        self.active_clip_hash = Some(fnv1a_64(payload.as_bytes()));
        if let Some(it) = self.items.iter_mut().find(|x| x.id == id) {
            it.use_count = it.use_count.saturating_add(1);
            self.dirty = true;
        }
        let msg = match note {
            Some(tag) => format!("Copied clip #{id} ({tag}, {} B) to clipboard", payload.len()),
            None => format!("Restored clip #{id} ({} B) to FreeModOS clipboard", payload.len()),
        };
        self.set_status(msg, StatusTone::Success);
    }

    pub fn open_compose_new(&mut self) {
        self.confirm_clear = false;
        self.search_focused = false;
        self.compose = Some(ComposeState {
            editing_id: None,
            buffer: String::new(),
            pin_on_save: false,
        });
        self.set_status("Compose new snippet — Enter for newline, Esc to cancel", StatusTone::Neutral);
    }

    pub fn open_compose_edit_selected(&mut self) {
        let Some(item) = self.selected_item().cloned() else {
            self.open_compose_new();
            return;
        };
        self.confirm_clear = false;
        self.search_focused = false;
        self.compose = Some(ComposeState {
            editing_id: Some(item.id),
            buffer: item.text,
            pin_on_save: item.pinned,
        });
        self.set_status(format!("Editing clip #{}", item.id), StatusTone::Neutral);
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut out = String::new();
        out.push_str(STORAGE_MAGIC);
        out.push('\n');
        out.push_str(&format!("next_id={}\n", self.next_id));
        out.push_str(&format!("seq_clock={}\n", self.seq_clock));
        out.push_str(&format!("poll={}\n", if self.poll_enabled { 1 } else { 0 }));
        let mut bytes = out.into_bytes();
        for it in &self.items {
            let hdr = format!(
                "ITEM {} {} {} {} {}\n",
                it.id,
                if it.pinned { 1 } else { 0 },
                it.updated_seq,
                it.use_count,
                it.text.len()
            );
            bytes.extend_from_slice(hdr.as_bytes());
            bytes.extend_from_slice(it.text.as_bytes());
            bytes.push(b'\n');
        }
        bytes
    }

    pub fn deserialize(raw: &[u8]) -> Option<Self> {
        let mut pos = 0usize;
        let first = read_line_bytes(raw, &mut pos)?;
        if first != STORAGE_MAGIC.as_bytes() {
            return None;
        }
        let mut eng = Self::new_empty();
        let mut max_id = 0u64;
        let mut max_seq = 0u64;
        while pos < raw.len() {
            let Some(line_b) = read_line_bytes(raw, &mut pos) else {
                break;
            };
            if line_b.is_empty() {
                continue;
            }
            let Ok(line) = core::str::from_utf8(line_b) else {
                continue;
            };
            if let Some(v) = line.strip_prefix("next_id=") {
                if let Ok(n) = v.trim().parse::<u64>() {
                    eng.next_id = n.max(1);
                }
            } else if let Some(v) = line.strip_prefix("seq_clock=") {
                if let Ok(n) = v.trim().parse::<u64>() {
                    eng.seq_clock = n.max(1);
                }
            } else if let Some(v) = line.strip_prefix("poll=") {
                eng.poll_enabled = v.trim() != "0";
            } else if let Some(rest) = line.strip_prefix("ITEM ") {
                let mut parts = rest.split_ascii_whitespace();
                let id = parts.next().and_then(|s| s.parse::<u64>().ok())?;
                let pinned = parts.next().map(|s| s == "1").unwrap_or(false);
                let updated_seq = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(1);
                let use_count = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(1);
                let len = parts.next().and_then(|s| s.parse::<usize>().ok())?;
                if len > MAX_CLIP_BYTES || pos.saturating_add(len) > raw.len() {
                    break;
                }
                let payload = &raw[pos..pos + len];
                pos += len;
                if pos < raw.len() && raw[pos] == b'\n' {
                    pos += 1;
                }
                if eng.items.len() < MAX_HISTORY_ITEMS {
                    let text = String::from_utf8_lossy(payload).into_owned();
                    max_id = max_id.max(id);
                    max_seq = max_seq.max(updated_seq);
                    eng.items
                        .push(ClipItem::new(id, text, pinned, updated_seq, use_count));
                }
            }
        }
        eng.next_id = eng.next_id.max(max_id.saturating_add(1));
        eng.seq_clock = eng.seq_clock.max(max_seq.saturating_add(1));
        eng.ensure_valid_selection(7);
        eng.status_msg = format!(
            "Loaded {} saved clip{} from /home/.appdata/cliptray",
            eng.items.len(),
            plural_s(eng.items.len())
        );
        Some(eng)
    }
}

fn read_line_bytes<'a>(raw: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    if *pos >= raw.len() {
        return None;
    }
    let start = *pos;
    let mut end = start;
    while end < raw.len() && raw[end] != b'\n' {
        end += 1;
    }
    *pos = if end < raw.len() { end + 1 } else { raw.len() };
    let mut slice = &raw[start..end];
    if let Some(stripped) = slice.strip_suffix(b"\r") {
        slice = stripped;
    }
    Some(slice)
}

pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    haystack.to_ascii_lowercase().contains(needle_lower)
}

pub fn classify_text(text: &str) -> ClipKind {
    let t = text.trim();
    if t.is_empty() {
        return ClipKind::Text;
    }
    let first = t.lines().next().unwrap_or("").trim();
    if first.starts_with("http://")
        || first.starts_with("https://")
        || first.starts_with("ftp://")
        || first.starts_with("file://")
    {
        return ClipKind::Url;
    }
    let cmd_prefixes = [
        "cargo ", "git ", "ls ", "cd ", "cp ", "mv ", "rm ", "mkdir ", "cat ", "grep ",
        "clip ", "pkg ", "ssh ", "scp ", "curl ", "python", "export ", "./", "sudo ",
    ];
    if t.lines().count() <= 2
        && (cmd_prefixes.iter().any(|p| first.starts_with(p)) || first.starts_with("$ "))
    {
        return ClipKind::Command;
    }
    let looks_json = (t.starts_with('{') && t.ends_with('}'))
        || (t.starts_with('[') && t.ends_with(']'));
    let looks_sql = {
        let up = first.to_ascii_uppercase();
        up.starts_with("SELECT ")
            || up.starts_with("INSERT ")
            || up.starts_with("UPDATE ")
            || up.starts_with("DELETE ")
            || up.starts_with("CREATE ")
    };
    let looks_code = looks_json
        || looks_sql
        || first.starts_with("pub fn ")
        || first.starts_with("fn ")
        || first.starts_with("struct ")
        || first.starts_with("enum ")
        || first.starts_with("impl ")
        || first.starts_with("use ")
        || first.starts_with("const ")
        || first.starts_with("#include")
        || first.starts_with("def ")
        || first.starts_with("function ")
        || (t.contains('{') && t.contains('}') && (t.contains(';') || t.contains("->")));
    if looks_code {
        return ClipKind::Code;
    }
    ClipKind::Text
}

pub fn apply_transform(text: &str, kind: TransformKind) -> String {
    match kind {
        TransformKind::Trim => text.trim().to_string(),
        TransformKind::Upper => text.to_uppercase(),
        TransformKind::Lower => text.to_lowercase(),
        TransformKind::SingleLine => {
            let mut out = String::new();
            for (i, part) in text.split_whitespace().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                out.push_str(part);
            }
            out
        }
    }
}

/// Wraps text into `(source_line_number_opt, slice_text)` visual lines of at most `max_cols` cols,
/// breaking at spaces when possible so identifiers and words do not split awkwardly mid-word.
pub fn wrap_lines(text: &str, max_cols: usize) -> Vec<(Option<usize>, String)> {
    let cols = max_cols.max(8);
    let mut out = Vec::new();
    if text.is_empty() {
        out.push((Some(1), String::new()));
        return out;
    }
    for (idx, raw_line) in text.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let line_no = idx + 1;
        if line.is_empty() {
            out.push((Some(line_no), String::new()));
            continue;
        }
        // Expand tabs and strip control chars first.
        let mut clean = String::new();
        for ch in line.chars() {
            if ch == '\t' {
                clean.push_str("  ");
            } else if !ch.is_control() {
                clean.push(ch);
            }
        }
        if clean.is_empty() {
            out.push((Some(line_no), String::new()));
            continue;
        }
        let mut rest = clean.as_str();
        let mut first_chunk = true;
        while !rest.is_empty() {
            let mut cur_w = 0usize;
            let mut split_byte = rest.len();
            let mut last_space_byte: Option<usize> = None;
            let mut overflowed = false;
            for (bidx, ch) in rest.char_indices() {
                let w = if ch.is_ascii() { 1 } else { 2 };
                if cur_w + w > cols && bidx > 0 {
                    split_byte = bidx;
                    overflowed = true;
                    break;
                }
                cur_w += w;
                if ch == ' ' {
                    last_space_byte = Some(bidx);
                }
            }
            let (chunk, next_rest) = if overflowed {
                if let Some(sp) = last_space_byte {
                    if sp > 0 {
                        (&rest[..sp], rest[sp + 1..].trim_start_matches(' '))
                    } else {
                        (&rest[..split_byte], &rest[split_byte..])
                    }
                } else {
                    (&rest[..split_byte], &rest[split_byte..])
                }
            } else {
                (rest, "")
            };
            out.push((
                if first_chunk { Some(line_no) } else { None },
                String::from(chunk),
            ));
            first_chunk = false;
            rest = next_rest;
        }
    }
    out
}

pub const fn plural_s(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

/// Conservative detector for clipboard entries that appear to contain credentials,
/// API keys, bearer tokens, or private keys so semantic UI never leaks sensitive values.
pub fn looks_like_secret(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    if app_semantic::contains_secret_pattern(trimmed) {
        return true;
    }
    if trimmed.contains("-----BEGIN ") && trimmed.contains("PRIVATE KEY-----") {
        return true;
    }

    // Check high-signal provider token prefixes at token boundaries.
    for token in trimmed.split(|c: char| {
        c.is_whitespace() || matches!(c, '=' | ':' | '"' | '\'' | ',' | ';' | '(' | ')' | '{' | '}')
    }) {
        let tok_ok = |rest: &str, min_len: usize| -> bool {
            rest.len() >= min_len
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        };
        if let Some(rest) = token.strip_prefix("sk-") {
            if tok_ok(rest, 12) {
                return true;
            }
        }
        for pfx in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "glpat-"] {
            if let Some(rest) = token.strip_prefix(pfx) {
                if tok_ok(rest, 8) {
                    return true;
                }
            }
        }
        for pfx in ["xoxb-", "xoxp-", "xoxa-"] {
            if let Some(rest) = token.strip_prefix(pfx) {
                if tok_ok(rest, 10) {
                    return true;
                }
            }
        }
        if let Some(rest) = token.strip_prefix("AIza") {
            if tok_ok(rest, 16) {
                return true;
            }
        }
        if let Some(rest) = token.strip_prefix("AKIA") {
            if rest.len() == 16 && rest.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
                return true;
            }
        }
    }

    // Check Authorization Bearer tokens and explicit secret key=value / key:value lines.
    let lower = trimmed.to_ascii_lowercase();
    if let Some(idx) = lower.find("bearer ") {
        let after = trimmed[idx + 7..].trim_start();
        let tok = after.split_whitespace().next().unwrap_or("");
        if tok.len() >= 12 {
            return true;
        }
    }

    let secret_keys = [
        "password",
        "passwd",
        "api_key",
        "apikey",
        "secret_key",
        "access_token",
        "auth_token",
        "private_key",
        "client_secret",
    ];
    for line in lower.lines() {
        for key in secret_keys {
            let mut search_from = 0usize;
            while let Some(rel) = line[search_from..].find(key) {
                let pos = search_from + rel;
                let prev_ok = pos == 0
                    || !line.as_bytes()[pos - 1].is_ascii_alphanumeric()
                        && line.as_bytes()[pos - 1] != b'_';
                let after_key = &line[pos + key.len()..];
                if prev_ok {
                    let rest = after_key.trim_start_matches([' ', '\t', '"', '\'']);
                    if let Some(val_raw) = rest.strip_prefix('=').or_else(|| rest.strip_prefix(':')) {
                        let val = val_raw.trim().trim_matches(['"', '\'', ',', ';']);
                        if !val.is_empty() && val != "null" && val != "none" && val != "false" {
                            return true;
                        }
                    }
                }
                search_from = pos + key.len();
            }
        }
    }

    false
}

pub fn format_bytes(n: usize) -> String {
    if n < 1024 {
        format!("{n} B")
    } else {
        let kb = n / 1024;
        let tenths = ((n % 1024) * 10) / 1024;
        format!("{kb}.{tenths} KB")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn sample_init_populates_categories_and_pins() {
        let eng = ClipTrayEngine::new_with_samples();
        assert_eq!(eng.items.len(), 10);
        assert_eq!(eng.pinned_count(), 3);
        assert!(eng.count_for_tab(FilterTab::Code) >= 2);
        assert!(eng.count_for_tab(FilterTab::Urls) >= 2);
        assert!(eng.count_for_tab(FilterTab::Commands) >= 2);
        assert!(eng.count_for_tab(FilterTab::Text) >= 2);
        assert!(eng.selected_item().is_some());
    }

    #[test]
    fn capture_deduplicates_and_preserves_pin() {
        let mut eng = ClipTrayEngine::new_empty();
        let id1 = eng.capture_clipboard("hello world").unwrap();
        eng.toggle_pin(id1, 7);
        let id2 = eng.capture_clipboard("second item").unwrap();
        assert_ne!(id1, id2);
        let id_dup = eng.capture_clipboard("hello world").unwrap();
        assert_eq!(id_dup, id1);
        assert_eq!(eng.items.len(), 2);
        assert!(eng.get(id1).unwrap().pinned);
        // Under Recent sort, promoted duplicate moves to top.
        eng.sort = SortMode::Recent;
        assert_eq!(eng.filtered_ids()[0], id1);
    }

    #[test]
    fn search_and_tab_filtering_are_case_insensitive() {
        let mut eng = ClipTrayEngine::new_with_samples();
        eng.set_query(String::from("FREEMODOS"), 7);
        let matches = eng.filtered_ids();
        assert!(matches.len() >= 2);
        for id in matches {
            let txt = &eng.get(id).unwrap().text;
            assert!(txt.to_ascii_lowercase().contains("freemodos"));
        }
        eng.set_filter(FilterTab::Urls, 7);
        let url_matches = eng.filtered_ids();
        assert_eq!(url_matches.len(), 1);
        assert_eq!(eng.get(url_matches[0]).unwrap().kind, ClipKind::Url);
    }

    #[test]
    fn two_step_clear_keeps_pinned_items() {
        let mut eng = ClipTrayEngine::new_with_samples();
        let pinned_before = eng.pinned_count();
        let total_before = eng.items.len();
        assert!(pinned_before > 0);
        assert!(total_before > pinned_before);

        // First press arms confirmation, deletes nothing.
        let removed1 = eng.press_clear_history(7);
        assert_eq!(removed1, 0);
        assert!(eng.confirm_clear);
        assert_eq!(eng.items.len(), total_before);

        // Second press deletes unpinned only.
        let removed2 = eng.press_clear_history(7);
        assert_eq!(removed2, total_before - pinned_before);
        assert!(!eng.confirm_clear);
        assert_eq!(eng.items.len(), pinned_before);
        assert!(eng.items.iter().all(|it| it.pinned));
    }

    #[test]
    fn persistence_roundtrips_multiline_utf8_and_korean() {
        let mut eng = ClipTrayEngine::new_empty();
        let id1 = eng.save_composed("Line 1\nLine 2\n한글 클립보드 테스트", true, None).unwrap();
        let id2 = eng.save_composed("{\"k\": \"v\\n1\"}", false, None).unwrap();
        eng.mark_restored(id1, "Line 1\nLine 2\n한글 클립보드 테스트", None);
        eng.poll_enabled = false;

        let blob = eng.serialize();
        let loaded = ClipTrayEngine::deserialize(&blob).expect("valid blob");
        assert_eq!(loaded.items.len(), 2);
        assert!(!loaded.poll_enabled);
        let a = loaded.get(id1).unwrap();
        assert_eq!(a.text, "Line 1\nLine 2\n한글 클립보드 테스트");
        assert!(a.pinned);
        assert_eq!(a.use_count, 2);
        assert_eq!(loaded.get(id2).unwrap().text, "{\"k\": \"v\\n1\"}");
    }

    #[test]
    fn deserialize_handles_corrupt_or_truncated_data_without_panic() {
        assert!(ClipTrayEngine::deserialize(b"").is_none());
        assert!(ClipTrayEngine::deserialize(b"GARBAGE\n123").is_none());
        let truncated = b"CLIPTRAY1\nnext_id=5\nITEM 1 1 2 1 9999\nabc";
        let partial = ClipTrayEngine::deserialize(truncated).unwrap();
        assert!(partial.items.is_empty());
    }

    #[test]
    fn auto_classifier_detects_all_four_categories() {
        assert_eq!(classify_text("https://freemodos.com/docs"), ClipKind::Url);
        assert_eq!(classify_text("cargo build --release"), ClipKind::Command);
        assert_eq!(classify_text("pub fn add(a: i32, b: i32) -> i32 { a + b }"), ClipKind::Code);
        assert_eq!(classify_text("{\"ok\": true}"), ClipKind::Code);
        assert_eq!(classify_text("SELECT * FROM users;"), ClipKind::Code);
        assert_eq!(classify_text("Remember to buy coffee tomorrow."), ClipKind::Text);
    }

    #[test]
    fn transforms_and_line_wrapping_work_accurately() {
        assert_eq!(apply_transform("  hello \n\t world  ", TransformKind::Trim), "hello \n\t world");
        assert_eq!(apply_transform("Abc 123", TransformKind::Upper), "ABC 123");
        assert_eq!(apply_transform("Abc 123", TransformKind::Lower), "abc 123");
        assert_eq!(apply_transform("  foo\n\n  bar\tbaz  ", TransformKind::SingleLine), "foo bar baz");

        let wrapped = wrap_lines("1234567890ABCDEF\nsecond", 10);
        assert_eq!(wrapped.len(), 3);
        assert_eq!(wrapped[0], (Some(1), String::from("1234567890")));
        assert_eq!(wrapped[1], (None, String::from("ABCDEF")));
        assert_eq!(wrapped[2], (Some(2), String::from("second")));

        let word_wrapped = wrap_lines("pub fn clamp(v: i32, lo: i32, hi: i32)", 24);
        assert_eq!(word_wrapped[0], (Some(1), String::from("pub fn clamp(v: i32,")));
        assert_eq!(word_wrapped[1], (None, String::from("lo: i32, hi: i32)")));
    }

    #[test]
    fn eviction_preserves_pinned_entries_at_capacity() {
        let mut eng = ClipTrayEngine::new_empty();
        let pin_id = eng.save_composed("keep me forever", true, None).unwrap();
        for i in 0..(MAX_HISTORY_ITEMS + 15) {
            eng.capture_clipboard(&format!("ephemeral clip #{i}"));
        }
        assert_eq!(eng.items.len(), MAX_HISTORY_ITEMS);
        assert!(eng.get(pin_id).is_some(), "pinned clip must survive history eviction");
    }

    #[test]
    fn sorting_modes_order_clips_deterministically() {
        let mut eng = ClipTrayEngine::new_empty();
        let a = eng.capture_clipboard("alpha").unwrap();
        let b = eng.capture_clipboard("beta").unwrap();
        let c = eng.capture_clipboard("gamma").unwrap();
        eng.toggle_pin(a, 7);
        for _ in 0..5 {
            eng.mark_restored(b, "beta", None);
        }

        eng.sort = SortMode::PinnedFirst;
        assert_eq!(eng.filtered_ids(), vec![a, c, b]);

        eng.sort = SortMode::Recent;
        assert_eq!(eng.filtered_ids(), vec![c, b, a]);

        eng.sort = SortMode::MostUsed;
        assert_eq!(eng.filtered_ids(), vec![b, a, c]);
    }

    #[test]
    fn filter_tab_prev_roundtrips_and_secret_detector_has_no_false_positives() {
        for tab in FilterTab::ALL {
            assert_eq!(tab.next().prev(), tab);
            assert_eq!(tab.prev().next(), tab);
        }

        let eng = ClipTrayEngine::new_with_samples();
        for it in &eng.items {
            assert!(
                !looks_like_secret(&it.text),
                "starter clip #{} falsely flagged as secret",
                it.id
            );
        }

        assert!(looks_like_secret("sk-proj-abc1234567890XYZ"));
        assert!(looks_like_secret("ghp_1234567890abcdef"));
        assert!(looks_like_secret("Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig"));
        assert!(looks_like_secret("password=hunter2"));
        assert!(looks_like_secret("{\"api_key\": \"secret-val-99\"}"));
        assert!(looks_like_secret("-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----"));
        assert!(!looks_like_secret("https://freemodos.com/docs/password-guide"));
    }

    #[test]
    fn save_composed_resets_incompatible_filter_so_new_clip_is_visible() {
        let mut eng = ClipTrayEngine::new_with_samples();
        eng.set_filter(FilterTab::Urls, 7);
        let id = eng.save_composed("plain reminder note", false, None).unwrap();
        assert_eq!(eng.filter, FilterTab::All);
        assert!(eng.query.is_empty());
        assert!(eng.filtered_ids().contains(&id));
        assert_eq!(eng.selected_id, Some(id));
    }
}
