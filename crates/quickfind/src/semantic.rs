//! Pure `no_std + alloc` UI state, OS-Native Semantic Control v3 tree builder,
//! declarative command schema, bounded semantic logger, and direct `OP_SEMANTIC_ACT`
//! handler for QuickFind. Compiles identically on host (`cargo test`) and bare-metal
//! FreeModOS (`x86_64-unknown-none`).

use crate::{
    engine::{
        default_preset_queries, format_app_version, format_bytes_preview, format_size,
        push_recent_query, run_search, starter_file_bytes, toggle_pin, EntryKind, IndexStats,
        IndexedEntry, MatchMode, PersistedState, PreviewContent, Scope, SearchHit, SizeFilter,
        SortMode,
    },
    layout::{
        InspectorTab, Layout, APP_CTL_RECT, HEADING_TITLE_RECT, VISIBLE_PRESETS, VISIBLE_ROWS,
    },
};
use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, sanitize_utf8, verb_eq,
    CommandSpec, LogActor, LogKind, LogLevel, Role, SemanticAction, SemanticLogger,
    SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_SCROLL, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;

pub const APP_ID: &str = "quickfind";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Cross-target timestamp in milliseconds (pure integer, zero float).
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

// Stable, readable semantic node IDs (`NID_APP_CTL = 1` reserved by `app_semantic`).
// 10..29: Tabs & navigation
pub const NODE_TAB_SCOPE_ALL: u32 = 10;
pub const NODE_TAB_SCOPE_APPS: u32 = 11;
pub const NODE_TAB_SCOPE_DOCS: u32 = 12;
pub const NODE_TAB_SCOPE_CODE: u32 = 13;
pub const NODE_TAB_SCOPE_MEDIA: u32 = 14;
pub const NODE_TAB_SCOPE_PINNED: u32 = 15;
pub const NODE_TAB_INSPECTOR_PREVIEW: u32 = 20;
pub const NODE_TAB_INSPECTOR_QUERIES: u32 = 21;

// 30..59: Toolbar & inspector action controls
pub const NODE_BTN_CLEAR: u32 = 30;
pub const NODE_BTN_REINDEX: u32 = 31;
pub const NODE_BTN_SIZE_FILTER: u32 = 32;
pub const NODE_BTN_SORT: u32 = 33;
pub const NODE_BTN_MATCH_MODE: u32 = 34;
pub const NODE_BTN_ACTION_OPEN: u32 = 40;
pub const NODE_BTN_ACTION_COPY: u32 = 41;
pub const NODE_CHK_ACTION_PIN: u32 = 42;

// 60..79: Textboxes & inputs
pub const NODE_SEARCH_INPUT: u32 = 60;

// 80..119: ScrollArea/List containers & visible rows (with parent_id links)
pub const NODE_RESULTS_LIST: u32 = 80;
pub const NODE_RESULT_ROW_BASE: u32 = 81; // 81..=90 (10 visible rows, parent_id = NODE_RESULTS_LIST)
pub const NODE_PRESETS_LIST: u32 = 99;
pub const NODE_PRESET_ROW_BASE: u32 = 100; // 100..=106 (7 visible presets, parent_id = NODE_PRESETS_LIST)

// 120..139: Readouts, metadata, preview, and status outputs
pub const NODE_HEADING_TITLE: u32 = 120;
pub const NODE_HITS_SUMMARY: u32 = 121;
pub const NODE_SELECTED_HEADER: u32 = 122;
pub const NODE_SELECTED_META: u32 = 123;
pub const NODE_PREVIEW_INFO: u32 = 124;
pub const NODE_PREVIEW_CONTENT: u32 = 125;
pub const NODE_STATUS: u32 = 126;

/// Declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "query",
        args: "<TEXT>",
        summary: "Set search query (ext:, in:, >size, !neg, app:)",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear query and reset scope/size filters",
    },
    CommandSpec {
        verb: "scope",
        args: "<all|apps|docs|code|media|pinned>",
        summary: "Switch active filter scope tab",
    },
    CommandSpec {
        verb: "size",
        args: "<any|1k|10k|100k|next>",
        summary: "Set or cycle minimum file size filter",
    },
    CommandSpec {
        verb: "sort",
        args: "<relevance|name|size|ext|next>",
        summary: "Set or cycle result sort ordering",
    },
    CommandSpec {
        verb: "mode",
        args: "<fuzzy|exact|glob|regex|next>",
        summary: "Set or cycle query matching algorithm",
    },
    CommandSpec {
        verb: "select",
        args: "<idx|up|down|top|bottom>",
        summary: "Select search result by index or step",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N>",
        summary: "Scroll search results viewport",
    },
    CommandSpec {
        verb: "open",
        args: "",
        summary: "Open selected file, browse folder, or launch app",
    },
    CommandSpec {
        verb: "copy",
        args: "",
        summary: "Copy selected item full path to clipboard",
    },
    CommandSpec {
        verb: "pin",
        args: "[toggle|on|off]",
        summary: "Pin or unpin selected item",
    },
    CommandSpec {
        verb: "inspector",
        args: "<preview|queries>",
        summary: "Switch inspector Preview or Queries tab",
    },
    CommandSpec {
        verb: "preset",
        args: "<idx>",
        summary: "Apply preset or recent query by index",
    },
    CommandSpec {
        verb: "reindex",
        args: "",
        summary: "Rescan /home and /home/apps file index",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh index, scope, and match summary",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusTarget {
    SearchInput,
    ResultsList,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTone {
    Ok,
    Info,
    Warn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetItem {
    pub query: String,
    pub desc: String,
    pub is_recent: bool,
}

/// OS side effects requested by pure `handle_semantic_act` mutations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SemanticSideEffects {
    pub persist: bool,
    pub sync_preview: bool,
    pub reindex: bool,
    pub open_selected: bool,
    pub copy_selected_path: bool,
}

/// Pure QuickFind application state shared by bare-metal GUI and host unit tests.
#[derive(Clone, Debug)]
pub struct QuickFindState {
    pub entries: Vec<IndexedEntry>,
    pub stats: IndexStats,
    pub hits: Vec<SearchHit>,
    pub query: String,
    pub caret: usize,
    pub focus: FocusTarget,
    pub scope: Scope,
    pub size_filter: SizeFilter,
    pub sort: SortMode,
    pub mode: MatchMode,
    pub pinned_paths: Vec<String>,
    pub recent_queries: Vec<String>,
    pub selected: usize,
    pub scroll: usize,
    pub inspector_tab: InspectorTab,
    pub preview_for_path: String,
    pub preview: PreviewContent,
    pub status_msg: String,
    pub status_tone: StatusTone,
    pub sem_log: SemanticLogger,
}

impl QuickFindState {
    pub fn new(entries: Vec<IndexedEntry>, stats: IndexStats, persisted: PersistedState) -> Self {
        let mut sem_log = SemanticLogger::new("quickfind");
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
            "quickfind",
            &format!(
                "indexed={} apps={} files={}",
                stats.total_entries, stats.app_count, stats.file_count
            ),
        );
        let mut st = Self {
            entries,
            stats,
            hits: Vec::new(),
            query: String::new(),
            caret: 0,
            focus: FocusTarget::SearchInput,
            scope: persisted.scope,
            size_filter: SizeFilter::Any,
            sort: persisted.sort,
            mode: persisted.mode,
            pinned_paths: persisted.pinned_paths,
            recent_queries: persisted.recent_queries,
            selected: 0,
            scroll: 0,
            inspector_tab: InspectorTab::Preview,
            preview_for_path: String::new(),
            preview: PreviewContent::Empty,
            status_msg: String::new(),
            status_tone: StatusTone::Ok,
            sem_log,
        };
        st.refresh_search(true);
        st.set_status(
            StatusTone::Ok,
            format!(
                "Indexed {} items ({} apps, {} files, {} dirs) in {} ms",
                st.stats.total_entries,
                st.stats.app_count,
                st.stats.file_count,
                st.stats.dir_count,
                st.stats.scan_ms
            ),
        );
        st
    }

    pub fn persisted_state(&self) -> PersistedState {
        PersistedState {
            scope: self.scope,
            sort: self.sort,
            mode: self.mode,
            pinned_paths: self.pinned_paths.clone(),
            recent_queries: self.recent_queries.clone(),
        }
    }

    pub fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
        self.status_tone = tone;
        self.status_msg = msg.into();
    }

    pub fn refresh_search(&mut self, reset_selection: bool) {
        self.hits = run_search(
            &self.entries,
            &self.query,
            self.scope,
            self.size_filter,
            self.sort,
            self.mode,
            &self.pinned_paths,
        );
        if self.hits.is_empty() {
            self.selected = 0;
            self.scroll = 0;
        } else if reset_selection {
            self.selected = 0;
            self.scroll = 0;
        } else {
            if self.selected >= self.hits.len() {
                self.selected = self.hits.len() - 1;
            }
            self.ensure_selected_visible();
        }
    }

    pub fn ensure_selected_visible(&mut self) {
        if self.hits.is_empty() {
            self.scroll = 0;
            return;
        }
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + VISIBLE_ROWS {
            self.scroll = self.selected + 1 - VISIBLE_ROWS;
        }
        let max_scroll = self.hits.len().saturating_sub(VISIBLE_ROWS);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
    }

    pub fn selected_hit(&self) -> Option<&SearchHit> {
        self.hits.get(self.selected)
    }

    pub fn selected_entry(&self) -> Option<&IndexedEntry> {
        let hit = self.hits.get(self.selected)?;
        self.entries.get(hit.index)
    }

    pub fn visible_results(&self) -> usize {
        self.hits.len().saturating_sub(self.scroll).min(VISIBLE_ROWS)
    }

    pub fn build_preset_items(&self) -> Vec<PresetItem> {
        let mut list = Vec::new();
        for q in self.recent_queries.iter().take(2) {
            list.push(PresetItem {
                query: q.clone(),
                desc: String::from("Recent search"),
                is_recent: true,
            });
        }
        for &(q, desc) in default_preset_queries() {
            if list.len() >= VISIBLE_PRESETS {
                break;
            }
            if !list.iter().any(|p| p.query.eq_ignore_ascii_case(q)) {
                list.push(PresetItem {
                    query: String::from(q),
                    desc: String::from(desc),
                    is_recent: false,
                });
            }
        }
        list
    }

    pub fn query_char_len(&self) -> usize {
        self.query.chars().count()
    }

    pub fn caret_byte_index(&self) -> usize {
        self.query
            .char_indices()
            .nth(self.caret)
            .map(|(i, _)| i)
            .unwrap_or(self.query.len())
    }

    pub fn set_query(&mut self, new_query: &str) {
        let clean = sanitize_utf8(new_query, 96);
        self.query = clean;
        self.caret = self.query_char_len();
        self.focus = FocusTarget::SearchInput;
        self.refresh_search(true);
    }

    pub fn insert_char(&mut self, ch: char) {
        if self.query_char_len() >= 96 {
            return;
        }
        let idx = self.caret_byte_index();
        self.query.insert(idx, ch);
        self.caret += 1;
        self.focus = FocusTarget::SearchInput;
        self.refresh_search(true);
    }

    pub fn backspace_char(&mut self) -> bool {
        if self.caret == 0 {
            return false;
        }
        let prev_char = self.caret - 1;
        let start = self
            .query
            .char_indices()
            .nth(prev_char)
            .map(|(i, _)| i)
            .unwrap_or(0);
        let end = self.caret_byte_index();
        if start < end && end <= self.query.len() {
            self.query.replace_range(start..end, "");
            self.caret = prev_char;
            self.refresh_search(true);
            return true;
        }
        false
    }

    pub fn delete_char(&mut self) -> bool {
        let len = self.query_char_len();
        if self.caret >= len {
            return false;
        }
        let start = self.caret_byte_index();
        let end = self
            .query
            .char_indices()
            .nth(self.caret + 1)
            .map(|(i, _)| i)
            .unwrap_or(self.query.len());
        if start < end && end <= self.query.len() {
            self.query.replace_range(start..end, "");
            self.refresh_search(true);
            return true;
        }
        false
    }

    pub fn toggle_pin_selected(&mut self) -> bool {
        let Some(entry) = self.selected_entry().cloned() else {
            self.set_status(StatusTone::Warn, "Select an item to pin.");
            return false;
        };
        let now_pinned = toggle_pin(&mut self.pinned_paths, &entry.path);
        self.refresh_search(false);
        if now_pinned {
            self.set_status(StatusTone::Ok, format!("Pinned {}", entry.name));
        } else {
            self.set_status(StatusTone::Info, format!("Unpinned {}", entry.name));
        }
        true
    }

    pub fn set_scope(&mut self, scope: Scope) {
        self.scope = scope;
        self.refresh_search(true);
        self.set_status(
            StatusTone::Info,
            format!("Scope: {} ({} matches)", scope.label(), self.hits.len()),
        );
    }

    pub fn cycle_scope(&mut self, forward: bool) {
        let next = if forward {
            self.scope.next()
        } else {
            self.scope.prev()
        };
        self.set_scope(next);
    }

    pub fn set_size_filter(&mut self, size: SizeFilter) {
        self.size_filter = size;
        self.refresh_search(true);
        self.set_status(
            StatusTone::Info,
            format!(
                "Size filter: {} ({} matches)",
                self.size_filter.label(),
                self.hits.len()
            ),
        );
    }

    pub fn cycle_size_filter(&mut self) {
        self.set_size_filter(self.size_filter.next());
    }

    pub fn set_sort(&mut self, sort: SortMode) {
        self.sort = sort;
        self.refresh_search(false);
        self.set_status(
            StatusTone::Info,
            format!("Sorted by {}", self.sort.label()),
        );
    }

    pub fn cycle_sort(&mut self) {
        self.set_sort(self.sort.next());
    }

    pub fn set_mode(&mut self, mode: MatchMode) {
        self.mode = mode;
        self.refresh_search(true);
        self.set_status(
            StatusTone::Info,
            format!("Matcher switched to {}", self.mode.label()),
        );
    }

    pub fn cycle_mode(&mut self) {
        self.set_mode(self.mode.next());
    }

    pub fn clear_all(&mut self) {
        self.scope = Scope::All;
        self.size_filter = SizeFilter::Any;
        self.set_query("");
        self.set_status(
            StatusTone::Info,
            format!("Cleared query and reset filters ({} matches)", self.hits.len()),
        );
    }

    pub fn set_inspector_tab(&mut self, tab: InspectorTab) {
        self.inspector_tab = tab;
        match tab {
            InspectorTab::Preview => {
                self.set_status(StatusTone::Info, "Inspector: Live Preview");
            }
            InspectorTab::Queries => {
                let count = self.build_preset_items().len();
                self.set_status(
                    StatusTone::Info,
                    format!("Inspector: Query Presets ({count} presets)"),
                );
            }
        }
    }

    pub fn apply_preset(&mut self, idx: usize) -> bool {
        let presets = self.build_preset_items();
        let Some(item) = presets.get(idx) else {
            return false;
        };
        self.scope = Scope::All;
        self.set_query(&item.query);
        self.inspector_tab = InspectorTab::Preview;
        self.set_status(
            StatusTone::Info,
            format!(
                "Applied query '{}' ({} matches)",
                item.query,
                self.hits.len()
            ),
        );
        true
    }

    pub fn select_abs(&mut self, abs_idx: usize) -> bool {
        if abs_idx >= self.hits.len() {
            return false;
        }
        self.selected = abs_idx;
        self.ensure_selected_visible();
        self.focus = FocusTarget::ResultsList;
        if let Some(entry) = self.selected_entry().cloned() {
            self.set_status(
                StatusTone::Info,
                format!("Selected {} ({})", entry.name, entry.path),
            );
        }
        true
    }

    /// Pure host-safe preview loader using embedded starter data and index metadata.
    #[cfg_attr(target_os = "none", allow(dead_code))]
    pub fn sync_preview_pure(&mut self) {
        let Some(entry) = self.selected_entry().cloned() else {
            self.preview_for_path.clear();
            self.preview = PreviewContent::Empty;
            return;
        };
        if self.preview_for_path == entry.path {
            return;
        }
        self.preview_for_path = entry.path.clone();
        self.preview = load_preview_pure(&entry, &self.entries);
    }

    pub fn build_semantic_tree(&self, layout: &Layout) -> SemanticTree {
        build_semantic_tree(self, layout)
    }

    pub fn handle_semantic_act(
        &mut self,
        node_id: u32,
        action: SemanticAction<'_>,
        fx: &mut SemanticSideEffects,
    ) -> SemanticOutcome {
        handle_semantic_act(self, node_id, action, fx)
    }
}

#[cfg_attr(target_os = "none", allow(dead_code))]
fn load_preview_pure(entry: &IndexedEntry, all_entries: &[IndexedEntry]) -> PreviewContent {
    if entry.kind == EntryKind::App {
        return PreviewContent::App {
            app_id: entry.app_id.clone(),
            version: entry.version.clone(),
            summary: entry.summary.clone(),
            exec_path: entry.entry_exec.clone(),
            caps_hint: String::from("standard"),
        };
    }
    if entry.is_dir {
        let mut children = Vec::new();
        let mut total = 0usize;
        for item in all_entries {
            if item.dir == entry.path {
                total += 1;
                if children.len() < 9 {
                    if item.is_dir {
                        children.push(format!("[DIR] {}", item.name));
                    } else {
                        children.push(format!("{}  ({})", item.name, format_size(item.size)));
                    }
                }
            }
        }
        return PreviewContent::Directory {
            child_count: total,
            children,
        };
    }
    if let Some(bytes) = starter_file_bytes(&entry.path) {
        return format_bytes_preview(bytes, bytes.len() as u64, 9, 30);
    }
    PreviewContent::Text {
        encoding: "N/A",
        lines: alloc::vec![format!("Path: {}", entry.path)],
        total_lines: 1,
        truncated: false,
    }
}

pub fn scope_node_id(scope: Scope) -> u32 {
    match scope {
        Scope::All => NODE_TAB_SCOPE_ALL,
        Scope::Apps => NODE_TAB_SCOPE_APPS,
        Scope::Docs => NODE_TAB_SCOPE_DOCS,
        Scope::Code => NODE_TAB_SCOPE_CODE,
        Scope::Media => NODE_TAB_SCOPE_MEDIA,
        Scope::Pinned => NODE_TAB_SCOPE_PINNED,
    }
}

fn scope_from_node_id(node_id: u32) -> Option<Scope> {
    match node_id {
        NODE_TAB_SCOPE_ALL => Some(Scope::All),
        NODE_TAB_SCOPE_APPS => Some(Scope::Apps),
        NODE_TAB_SCOPE_DOCS => Some(Scope::Docs),
        NODE_TAB_SCOPE_CODE => Some(Scope::Code),
        NODE_TAB_SCOPE_MEDIA => Some(Scope::Media),
        NODE_TAB_SCOPE_PINNED => Some(Scope::Pinned),
        _ => None,
    }
}

fn preview_semantic_summary(preview: &PreviewContent) -> (String, String) {
    match preview {
        PreviewContent::Empty => (
            String::from("Empty"),
            String::from("No item selected for preview."),
        ),
        PreviewContent::Text {
            encoding,
            lines,
            total_lines,
            truncated,
        } => {
            let hdr = if *truncated {
                format!("{encoding} · {total_lines}+ lines (preview)")
            } else {
                format!("{encoding} · {total_lines} lines")
            };
            let mut snippet = String::new();
            for line in lines.iter() {
                let t = line.trim();
                if t.is_empty() {
                    continue;
                }
                if !snippet.is_empty() {
                    snippet.push_str(" | ");
                }
                snippet.push_str(t);
                if snippet.len() >= 96 {
                    break;
                }
            }
            if snippet.is_empty() {
                snippet.push_str("(Blank text file)");
            }
            (hdr, snippet)
        }
        PreviewContent::Hex {
            format_label,
            rows,
            total_bytes,
        } => {
            let hdr = format!("{format_label} ({})", format_size(*total_bytes));
            let snippet = rows
                .first()
                .cloned()
                .unwrap_or_else(|| String::from("(No bytes)"));
            (hdr, snippet)
        }
        PreviewContent::Directory {
            child_count,
            children,
        } => {
            let hdr = format!("Directory ({child_count} entries)");
            let snippet = if children.is_empty() {
                String::from("(Empty directory)")
            } else {
                children.iter().take(4).cloned().collect::<Vec<_>>().join(", ")
            };
            (hdr, snippet)
        }
        PreviewContent::App {
            app_id,
            version,
            summary,
            exec_path,
            ..
        } => {
            let ver = format_app_version(version);
            let hdr = format!("App: {app_id} ({ver})");
            let snippet = if summary.is_empty() {
                exec_path.clone()
            } else {
                format!("{summary} [{exec_path}]")
            };
            (hdr, snippet)
        }
    }
}

/// Build the complete bounded OS-native Semantic Control v3 `SemanticTree` from `Layout`.
pub fn build_semantic_tree(state: &QuickFindState, layout: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Semantic Control v3 Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} hits | {} | {} | {}",
        state.hits.len(),
        state.scope.label(),
        state.mode.label(),
        state.sort.label()
    );
    tree.app_control(APP_CTL_RECT, "QuickFind Control", &ctl_summary);

    // Window heading
    tree.heading(
        NODE_HEADING_TITLE,
        HEADING_TITLE_RECT,
        "QuickFind — Instant Search & Launcher",
    );

    // Search input & top bar buttons
    tree.textbox(
        NODE_SEARCH_INPUT,
        layout.search_input,
        "Search Query",
        &state.query,
        state.focus == FocusTarget::SearchInput,
    );
    tree.button(
        NODE_BTN_CLEAR,
        layout.clear_btn,
        "Clear Search & Filters",
        true,
        false,
    );
    tree.button(
        NODE_BTN_REINDEX,
        layout.reindex_btn,
        "Reindex Files (F5)",
        true,
        false,
    );

    // Scope filter tabs
    for &(scope, rect) in &layout.scope_tabs {
        let label = if scope == Scope::Pinned && !state.pinned_paths.is_empty() {
            format!("Scope: Pinned ({})", state.pinned_paths.len())
        } else {
            format!("Scope: {}", scope.label())
        };
        tree.tab(scope_node_id(scope), rect, &label, state.scope == scope, false);
    }

    // Filter/sort/mode buttons
    let size_lbl = format!("Size Filter: {}", state.size_filter.label());
    tree.button(
        NODE_BTN_SIZE_FILTER,
        layout.size_btn,
        &size_lbl,
        true,
        state.size_filter != SizeFilter::Any,
    );
    tree.button(
        NODE_BTN_SORT,
        layout.sort_btn,
        state.sort.label(),
        true,
        state.sort != SortMode::Relevance,
    );
    tree.button(
        NODE_BTN_MATCH_MODE,
        layout.mode_btn,
        state.mode.label(),
        true,
        state.mode != MatchMode::Fuzzy,
    );

    // Search summary readout (LLM can immediately read hit counts + active filters)
    let summary_val = format!(
        "{} hits | {} | {} | {} | {} indexed",
        state.hits.len(),
        state.scope.label(),
        state.sort.label(),
        state.mode.label(),
        state.stats.total_entries
    );
    tree.label_val(NODE_HITS_SUMMARY, layout.results_header, "Matches", &summary_val);

    // Results ScrollArea container + visible result items (`parent_id = NODE_RESULTS_LIST`)
    let vis_count = state.visible_results();
    let list_val = if state.hits.is_empty() {
        String::from("0 matches")
    } else {
        format!(
            "Showing {}-{} of {} matches",
            state.scroll + 1,
            state.scroll + vis_count,
            state.hits.len()
        )
    };
    let mut scroll_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST;
    if state.focus == FocusTarget::ResultsList {
        scroll_st |= ST_FOCUSED;
    }
    tree.push(
        NODE_RESULTS_LIST,
        Role::ScrollArea,
        scroll_st,
        layout.results_panel,
        "Search Results",
        &list_val,
    );

    for vis_i in 0..vis_count {
        let abs_i = state.scroll + vis_i;
        let Some(hit) = state.hits.get(abs_i) else {
            break;
        };
        let Some(entry) = state.entries.get(hit.index) else {
            break;
        };
        let label = format!("#{}: [{}] {}", abs_i + 1, entry.kind.badge(), entry.name);
        let size_disp = if entry.is_dir {
            String::from("DIR")
        } else {
            format_size(entry.size)
        };
        let pin_tag = if hit.pinned { " | pinned" } else { "" };
        let val = format!("{} | {} | {} pts{}", entry.path, size_disp, hit.score, pin_tag);
        tree.list_item_in(
            NODE_RESULT_ROW_BASE + (vis_i as u32),
            NODE_RESULTS_LIST,
            layout.result_rows[vis_i],
            &label,
            &val,
            abs_i == state.selected,
        );
    }

    // Inspector selected item header, actions, and metadata (only emitted when an item is selected)
    if let (Some(hit), Some(entry)) = (state.selected_hit(), state.selected_entry()) {
        let hdr_val = format!("{} ({})", entry.name, entry.path);
        tree.label_val(
            NODE_SELECTED_HEADER,
            layout.inspector_header,
            "Selected Item",
            &hdr_val,
        );

        let open_label = if entry.kind == EntryKind::App || entry.ext == "elf" {
            "Launch App"
        } else if entry.is_dir {
            "Browse Folder"
        } else {
            "Open File"
        };
        tree.button(NODE_BTN_ACTION_OPEN, layout.action_open, open_label, true, false);
        tree.button(
            NODE_BTN_ACTION_COPY,
            layout.action_copy,
            "Copy Selected Path",
            true,
            false,
        );
        tree.checkbox(
            NODE_CHK_ACTION_PIN,
            layout.action_pin,
            "Pin Selected Item",
            hit.pinned,
            true,
        );

        let ext_or_ver = if entry.kind == EntryKind::App {
            format_app_version(&entry.version)
        } else if entry.is_dir {
            String::from("directory")
        } else if entry.ext.is_empty() {
            String::from("(none)")
        } else {
            format!(".{}", entry.ext)
        };
        let size_str = if entry.is_dir {
            String::from("Folder")
        } else {
            format_size(entry.size)
        };
        let meta_val = format!(
            "{} | {} | {} | {} pts | {}",
            entry.kind.label(),
            ext_or_ver,
            size_str,
            hit.score,
            if hit.pinned { "Pinned" } else { "Indexed" }
        );
        tree.label_val(NODE_SELECTED_META, layout.meta_card, "Metadata", &meta_val);
    }

    // Inspector tabs (always visible)
    tree.tab(
        NODE_TAB_INSPECTOR_PREVIEW,
        layout.tab_preview,
        "Inspector: Preview",
        state.inspector_tab == InspectorTab::Preview,
        false,
    );
    tree.tab(
        NODE_TAB_INSPECTOR_QUERIES,
        layout.tab_queries,
        "Inspector: Queries",
        state.inspector_tab == InspectorTab::Queries,
        false,
    );

    // Inspector body: either Preview readouts or interactive Preset Query items (`parent_id = NODE_PRESETS_LIST`)
    match state.inspector_tab {
        InspectorTab::Preview => {
            let (info, snippet) = preview_semantic_summary(&state.preview);
            tree.label_val(
                NODE_PREVIEW_INFO,
                layout.preview_info_rect(),
                "Preview Info",
                &info,
            );
            tree.panel(
                NODE_PREVIEW_CONTENT,
                layout.preview_snippet_rect(),
                "Preview Content",
                &snippet,
            );
        }
        InspectorTab::Queries => {
            let presets = state.build_preset_items();
            let shown = presets.len().min(VISIBLE_PRESETS);
            tree.list(
                NODE_PRESETS_LIST,
                layout.preview_body,
                "Query Presets",
                &format!("{shown} presets"),
            );
            for (i, item) in presets.iter().enumerate().take(VISIBLE_PRESETS) {
                let label = format!("Preset {}: {}", i + 1, item.query);
                tree.list_item_in(
                    NODE_PRESET_ROW_BASE + (i as u32),
                    NODE_PRESETS_LIST,
                    layout.preset_rows[i],
                    &label,
                    &item.desc,
                    false,
                );
            }
        }
    }

    // Footer status readout
    tree.label_val(NODE_STATUS, layout.status_bar, "Status", &state.status_msg);

    tree
}

/// Produce compact valid JSON (`<= 8 KiB`) describing QuickFind's Semantic Control v3 schema.
pub fn schema_json(state: &QuickFindState, layout: &Layout) -> String {
    let tree = build_semantic_tree(state, layout);
    format_schema_json(APP_ID, APP_VERSION, COMMANDS, &tree)
}

/// Merge entries logged during semantic dispatch back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, fallback_act_id: u32) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { fallback_act_id },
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
}

fn handle_results_scroll(state: &mut QuickFindState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = state.hits.len().saturating_sub(VISIBLE_ROWS);
    if verb_eq(s, "up") {
        state.scroll = state.scroll.saturating_sub(2);
    } else if verb_eq(s, "down") {
        state.scroll = (state.scroll + 2).min(max_scroll);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll = state.scroll.saturating_sub(VISIBLE_ROWS);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll = (state.scroll + VISIBLE_ROWS).min(max_scroll);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, state.scroll as i32, 2, 0, max_scroll as i32) {
        state.scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.set_status(
        StatusTone::Info,
        format!("Results scroll {}/{}", state.scroll, max_scroll),
    );
    SemanticOutcome::Ok
}

fn handle_results_adjust(
    state: &mut QuickFindState,
    raw: &str,
    fx: &mut SemanticSideEffects,
) -> SemanticOutcome {
    if state.hits.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_idx = (state.hits.len() - 1) as i32;
    let Some(next) = parse_adjust_delta(raw, state.selected as i32, 1, 0, max_idx) else {
        return SemanticOutcome::Unsupported;
    };
    state.select_abs(next.max(0) as usize);
    fx.sync_preview = true;
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against `QuickFindState`.
pub fn execute_command(
    state: &mut QuickFindState,
    raw: &str,
    fx: &mut SemanticSideEffects,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let outcome = execute_command_inner(state, verb, args, fx);
    if outcome == SemanticOutcome::Ok {
        let detail = if args.is_empty() { "ok" } else { args };
        state
            .sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, verb, "QuickFind Control", detail);
    }
    outcome
}

fn execute_command_inner(
    state: &mut QuickFindState,
    verb: &str,
    args: &str,
    fx: &mut SemanticSideEffects,
) -> SemanticOutcome {
    if verb_eq(verb, "query") {
        state.set_query(args);
        if state.query.is_empty() {
            state.set_status(
                StatusTone::Info,
                format!("Cleared search query ({} matches)", state.hits.len()),
            );
        } else {
            state.set_status(
                StatusTone::Info,
                format!("Query '{}' ({} matches)", state.query, state.hits.len()),
            );
        }
        fx.sync_preview = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clear") {
        state.clear_all();
        fx.persist = true;
        fx.sync_preview = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scope") {
        let (tok, _) = parse_command_line(args);
        let low = tok.to_ascii_lowercase();
        let Some(scope) = Scope::from_id(&low) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_scope(scope);
        fx.persist = true;
        fx.sync_preview = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "size") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() || verb_eq(tok, "next") {
            state.cycle_size_filter();
        } else if let Some(sz) = SizeFilter::from_id(tok) {
            state.set_size_filter(sz);
        } else {
            return SemanticOutcome::Unsupported;
        }
        fx.sync_preview = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sort") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() || verb_eq(tok, "next") {
            state.cycle_sort();
        } else if let Some(s) = SortMode::from_id(&tok.to_ascii_lowercase()) {
            state.set_sort(s);
        } else {
            return SemanticOutcome::Unsupported;
        }
        fx.persist = true;
        fx.sync_preview = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mode") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() || verb_eq(tok, "next") {
            state.cycle_mode();
        } else if let Some(m) = MatchMode::from_id(&tok.to_ascii_lowercase()) {
            state.set_mode(m);
        } else {
            return SemanticOutcome::Unsupported;
        }
        fx.persist = true;
        fx.sync_preview = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "select") {
        let (tok, _) = parse_command_line(args);
        if state.hits.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(tok, "up") {
            let target = state.selected.saturating_sub(1);
            state.select_abs(target);
            fx.sync_preview = true;
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "down") {
            let target = (state.selected + 1).min(state.hits.len() - 1);
            state.select_abs(target);
            fx.sync_preview = true;
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "top") || verb_eq(tok, "first") {
            state.select_abs(0);
            fx.sync_preview = true;
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "bottom") || verb_eq(tok, "last") {
            state.select_abs(state.hits.len() - 1);
            fx.sync_preview = true;
            return SemanticOutcome::Ok;
        }
        let Ok(idx) = tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if !state.select_abs(idx) {
            return SemanticOutcome::Unsupported;
        }
        fx.sync_preview = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        return handle_results_scroll(state, args);
    }

    if verb_eq(verb, "open") {
        let Some(entry) = state.selected_entry().cloned() else {
            return SemanticOutcome::Unsupported;
        };
        if !state.query.trim().is_empty() {
            push_recent_query(&mut state.recent_queries, &state.query);
            fx.persist = true;
        }
        if entry.is_dir {
            let filter = format!("in:{} ", entry.name);
            state.scope = Scope::All;
            state.set_query(&filter);
            state.set_status(StatusTone::Info, format!("Scoped into folder {}", entry.path));
            fx.sync_preview = true;
        } else {
            fx.open_selected = true;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "copy") {
        let Some(entry) = state.selected_entry().cloned() else {
            return SemanticOutcome::Unsupported;
        };
        fx.copy_selected_path = true;
        state.set_status(StatusTone::Ok, format!("Copied path: {}", entry.path));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "pin") {
        let Some(hit) = state.selected_hit().cloned() else {
            return SemanticOutcome::Unsupported;
        };
        let (tok, _) = parse_command_line(args);
        let want_toggle = if tok.is_empty() || verb_eq(tok, "toggle") {
            true
        } else if verb_eq(tok, "on") || verb_eq(tok, "true") {
            !hit.pinned
        } else if verb_eq(tok, "off") || verb_eq(tok, "false") {
            hit.pinned
        } else {
            return SemanticOutcome::Unsupported;
        };
        if want_toggle && state.toggle_pin_selected() {
            fx.persist = true;
            fx.sync_preview = true;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "inspector") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "preview") {
            state.set_inspector_tab(InspectorTab::Preview);
            fx.sync_preview = true;
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "queries") || verb_eq(tok, "presets") {
            state.set_inspector_tab(InspectorTab::Queries);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "preset") {
        let (tok, _) = parse_command_line(args);
        let Ok(idx) = tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if !state.apply_preset(idx) {
            return SemanticOutcome::Unsupported;
        }
        fx.sync_preview = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "reindex") {
        fx.reindex = true;
        state.set_status(StatusTone::Info, "Reindexing /home and /home/apps...");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        let mut verbs = String::new();
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                verbs.push(',');
            }
            verbs.push_str(c.verb);
        }
        state.set_status(
            StatusTone::Info,
            format!("Commands ({}): {}", COMMANDS.len(), verbs),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let layout = Layout::compute();
        let json = schema_json(state, &layout);
        state.set_status(
            StatusTone::Info,
            format!(
                "Schema v3: {} v{} ({} cmds, {} B)",
                APP_ID,
                APP_VERSION,
                COMMANDS.len(),
                json.len()
            ),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        state.set_status(
            StatusTone::Ok,
            format!(
                "{} hits | {} | {} | {} | {} indexed ({} pinned)",
                state.hits.len(),
                state.scope.label(),
                state.mode.label(),
                state.sort.label(),
                state.stats.total_entries,
                state.pinned_paths.len()
            ),
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch a direct semantic action (`OP_SEMANTIC_ACT`) against `QuickFindState`.
pub fn handle_semantic_act(
    state: &mut QuickFindState,
    node_id: u32,
    action: SemanticAction<'_>,
    fx: &mut SemanticSideEffects,
) -> SemanticOutcome {
    // 0. Reserved App Command Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd, fx)
            }
            SemanticAction::Invoke | SemanticAction::Focus => execute_command(state, "status", fx),
            SemanticAction::Toggle
            | SemanticAction::Select
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_) => SemanticOutcome::Unsupported,
        };
    }

    // 1. Search textbox
    if node_id == NODE_SEARCH_INPUT {
        return match action {
            SemanticAction::SetValue(text) => {
                state.set_query(text);
                if state.query.is_empty() {
                    state.set_status(
                        StatusTone::Info,
                        format!("Cleared search query ({} matches)", state.hits.len()),
                    );
                } else {
                    state.set_status(
                        StatusTone::Info,
                        format!("Query '{}' ({} matches)", state.query, state.hits.len()),
                    );
                }
                fx.sync_preview = true;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusTarget::SearchInput;
                state.caret = state.query_char_len();
                state.set_status(StatusTone::Info, "Search box focused.");
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) => execute_command(state, cmd, fx),
            SemanticAction::Toggle
            | SemanticAction::Select
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_) => SemanticOutcome::Unsupported,
        };
    }

    // 2. Scope tabs
    if let Some(scope) = scope_from_node_id(node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_scope(scope);
                fx.persist = true;
                fx.sync_preview = true;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(_)
            | SemanticAction::Toggle
            | SemanticAction::Focus
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_)
            | SemanticAction::Command(_) => SemanticOutcome::Unsupported,
        };
    }

    // 3. Inspector tabs
    if node_id == NODE_TAB_INSPECTOR_PREVIEW {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_inspector_tab(InspectorTab::Preview);
                fx.sync_preview = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }
    if node_id == NODE_TAB_INSPECTOR_QUERIES {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_inspector_tab(InspectorTab::Queries);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 4. Toolbar buttons & Results ScrollArea
    match node_id {
        NODE_BTN_CLEAR => {
            return match action {
                SemanticAction::Invoke => {
                    state.clear_all();
                    fx.persist = true;
                    fx.sync_preview = true;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        NODE_BTN_REINDEX => {
            return match action {
                SemanticAction::Invoke => {
                    fx.reindex = true;
                    state.set_status(StatusTone::Info, "Reindexing /home and /home/apps...");
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        NODE_BTN_SIZE_FILTER => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                    state.cycle_size_filter();
                    fx.sync_preview = true;
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => {
                    const ALL: [SizeFilter; 4] = [
                        SizeFilter::Any,
                        SizeFilter::Over1K,
                        SizeFilter::Over10K,
                        SizeFilter::Over100K,
                    ];
                    let cur = ALL.iter().position(|&s| s == state.size_filter).unwrap_or(0) as i32;
                    if let Some(next) = parse_adjust_delta(arg, cur, 1, 0, 3) {
                        state.set_size_filter(ALL[next as usize]);
                        fx.sync_preview = true;
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        NODE_BTN_SORT => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                    state.cycle_sort();
                    fx.persist = true;
                    fx.sync_preview = true;
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => {
                    const ALL: [SortMode; 4] = [
                        SortMode::Relevance,
                        SortMode::NameAsc,
                        SortMode::SizeDesc,
                        SortMode::ExtAsc,
                    ];
                    let cur = ALL.iter().position(|&s| s == state.sort).unwrap_or(0) as i32;
                    if let Some(next) = parse_adjust_delta(arg, cur, 1, 0, 3) {
                        state.set_sort(ALL[next as usize]);
                        fx.persist = true;
                        fx.sync_preview = true;
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        NODE_BTN_MATCH_MODE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                    state.cycle_mode();
                    fx.persist = true;
                    fx.sync_preview = true;
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => {
                    const ALL: [MatchMode; 4] = [
                        MatchMode::Fuzzy,
                        MatchMode::Exact,
                        MatchMode::Glob,
                        MatchMode::Regex,
                    ];
                    let cur = ALL.iter().position(|&m| m == state.mode).unwrap_or(0) as i32;
                    if let Some(next) = parse_adjust_delta(arg, cur, 1, 0, 3) {
                        state.set_mode(ALL[next as usize]);
                        fx.persist = true;
                        fx.sync_preview = true;
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        NODE_RESULTS_LIST => {
            return match action {
                SemanticAction::Focus => {
                    state.focus = FocusTarget::ResultsList;
                    state.set_status(StatusTone::Info, "Results list focused.");
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(arg) => handle_results_scroll(state, arg),
                SemanticAction::Adjust(arg) => handle_results_adjust(state, arg, fx),
                SemanticAction::Invoke
                | SemanticAction::SetValue(_)
                | SemanticAction::Toggle
                | SemanticAction::Select
                | SemanticAction::Command(_) => SemanticOutcome::Unsupported,
            };
        }
        _ => {}
    }

    // 5. Inspector item actions (only active when an item is selected)
    if matches!(
        node_id,
        NODE_BTN_ACTION_OPEN | NODE_BTN_ACTION_COPY | NODE_CHK_ACTION_PIN
    ) {
        let Some(entry) = state.selected_entry().cloned() else {
            return SemanticOutcome::NotFound;
        };
        return match node_id {
            NODE_BTN_ACTION_OPEN => match action {
                SemanticAction::Invoke => {
                    if !state.query.trim().is_empty() {
                        push_recent_query(&mut state.recent_queries, &state.query);
                        fx.persist = true;
                    }
                    if entry.is_dir {
                        let filter = format!("in:{} ", entry.name);
                        state.scope = Scope::All;
                        state.set_query(&filter);
                        state.set_status(
                            StatusTone::Info,
                            format!("Scoped into folder {}", entry.path),
                        );
                        fx.sync_preview = true;
                    } else {
                        fx.open_selected = true;
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NODE_BTN_ACTION_COPY => match action {
                SemanticAction::Invoke => {
                    fx.copy_selected_path = true;
                    state.set_status(StatusTone::Ok, format!("Copied path: {}", entry.path));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            NODE_CHK_ACTION_PIN => match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    if state.toggle_pin_selected() {
                        fx.persist = true;
                        fx.sync_preview = true;
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            },
            _ => SemanticOutcome::NotFound,
        };
    }

    // 6. Visible search result rows
    let vis_count = state.visible_results();
    if node_id >= NODE_RESULT_ROW_BASE && node_id < NODE_RESULT_ROW_BASE + (vis_count as u32) {
        let vis_i = (node_id - NODE_RESULT_ROW_BASE) as usize;
        let abs_i = state.scroll + vis_i;
        return match action {
            SemanticAction::Select | SemanticAction::Focus => {
                state.select_abs(abs_i);
                fx.sync_preview = true;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                if abs_i == state.selected {
                    // Already selected: trigger open/browse just like double-clicking.
                    if let Some(entry) = state.selected_entry().cloned() {
                        if !state.query.trim().is_empty() {
                            push_recent_query(&mut state.recent_queries, &state.query);
                            fx.persist = true;
                        }
                        if entry.is_dir {
                            let filter = format!("in:{} ", entry.name);
                            state.scope = Scope::All;
                            state.set_query(&filter);
                            state.set_status(
                                StatusTone::Info,
                                format!("Scoped into folder {}", entry.path),
                            );
                            fx.sync_preview = true;
                        } else {
                            fx.open_selected = true;
                        }
                    }
                } else {
                    state.select_abs(abs_i);
                    fx.sync_preview = true;
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_results_scroll(state, arg),
            SemanticAction::Adjust(arg) => handle_results_adjust(state, arg, fx),
            SemanticAction::SetValue(_)
            | SemanticAction::Toggle
            | SemanticAction::Command(_) => SemanticOutcome::Unsupported,
        };
    }

    // 7. Visible preset query rows (only present when InspectorTab::Queries is active)
    if state.inspector_tab == InspectorTab::Queries {
        let preset_count = state.build_preset_items().len().min(VISIBLE_PRESETS);
        if node_id >= NODE_PRESET_ROW_BASE
            && node_id < NODE_PRESET_ROW_BASE + (preset_count as u32)
        {
            let idx = (node_id - NODE_PRESET_ROW_BASE) as usize;
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    if state.apply_preset(idx) {
                        fx.sync_preview = true;
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
    }

    SemanticOutcome::NotFound
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{compute_stats, fallback_sample_entries};
    use crate::layout::{WIN_H, WIN_W};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SCHEMA_JSON_MAX,
        ST_CHECKED, ST_FOCUSED, ST_SELECTED,
    };

    fn make_state() -> QuickFindState {
        let entries = fallback_sample_entries();
        let stats = compute_stats(&entries, 4);
        let mut st = QuickFindState::new(entries, stats, PersistedState::default());
        st.sync_preview_pure();
        st
    }

    #[test]
    fn semantic_tree_is_valid_across_default_and_alternate_states() {
        let layout = Layout::compute();
        let mut st = make_state();

        // 1. Default state (Preview tab, All scope, populated hits)
        let tree = build_semantic_tree(&st, &layout);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(tree.len() <= app_semantic::MAX_NODES);
        assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(tree.find(NODE_RESULTS_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(
            tree.find(NODE_RESULT_ROW_BASE).unwrap().parent_id,
            NODE_RESULTS_LIST
        );
        assert_eq!(tree.find(NODE_SEARCH_INPUT).unwrap().role, Role::Textbox);
        assert_ne!(tree.find(NODE_SEARCH_INPUT).unwrap().states & ST_FOCUSED, 0);
        assert_ne!(tree.find(NODE_TAB_SCOPE_ALL).unwrap().states & ST_SELECTED, 0);
        assert!(tree.find(NODE_PREVIEW_CONTENT).is_some());
        assert!(tree.find(NODE_STATUS).unwrap().value.contains("Indexed"));
        assert!(tree.find(NODE_HITS_SUMMARY).unwrap().value.contains("hits"));

        // 2. Queries tab active (presets exposed under NODE_PRESETS_LIST, preview readouts omitted)
        st.set_inspector_tab(InspectorTab::Queries);
        let q_tree = build_semantic_tree(&st, &layout);
        q_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(q_tree.find(NODE_PRESETS_LIST).is_some());
        assert_eq!(
            q_tree.find(NODE_PRESET_ROW_BASE).unwrap().parent_id,
            NODE_PRESETS_LIST
        );
        assert!(q_tree.find(NODE_PREVIEW_CONTENT).is_none());
        assert_ne!(
            q_tree.find(NODE_TAB_INSPECTOR_QUERIES).unwrap().states & ST_SELECTED,
            0
        );

        // 3. Empty results state (inspector action buttons hidden, tree still valid)
        st.set_query("definitely_no_such_file_xyz_999");
        st.sync_preview_pure();
        let empty_tree = build_semantic_tree(&st, &layout);
        empty_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(empty_tree.find(NODE_BTN_ACTION_OPEN).is_none());
        assert!(empty_tree.find(NODE_RESULT_ROW_BASE).is_none());
        assert_eq!(empty_tree.find(NODE_RESULTS_LIST).unwrap().value, "0 matches");
    }

    #[test]
    fn handle_semantic_act_supports_set_value_select_toggle_invoke_focus_and_not_found() {
        let layout = Layout::compute();
        let mut st = make_state();
        let mut fx = SemanticSideEffects::default();

        // SetValue on Search Query filters live results
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SEARCH_INPUT, SemanticAction::SetValue("ext:md"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.query, "ext:md");
        assert!(fx.sync_preview);
        assert!(!st.hits.is_empty());
        assert!(st.hits.iter().all(|h| st.entries[h.index].ext == "md"));
        st.sync_preview_pure();
        let md_tree = build_semantic_tree(&st, &layout);
        md_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(md_tree.find(NODE_SEARCH_INPUT).unwrap().value, "ext:md");

        // Toggle on Pin Selected Item checks the checkbox and marks persist
        fx = SemanticSideEffects::default();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_CHK_ACTION_PIN, SemanticAction::Toggle, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(fx.persist);
        assert_eq!(st.pinned_paths.len(), 1);
        let pin_tree = build_semantic_tree(&st, &layout);
        assert_ne!(pin_tree.find(NODE_CHK_ACTION_PIN).unwrap().states & ST_CHECKED, 0);
        assert!(pin_tree
            .find(NODE_TAB_SCOPE_PINNED)
            .unwrap()
            .label
            .contains("(1)"));

        // Select on Scope: Docs tab switches scope
        fx = SemanticSideEffects::default();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_SCOPE_DOCS, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.scope, Scope::Docs);
        assert!(fx.persist);

        // Invoke on Clear Search & Filters resets query and scope
        fx = SemanticSideEffects::default();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_CLEAR, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.query.is_empty());
        assert_eq!(st.scope, Scope::All);

        // Focus on Results List and back to Search Input
        fx = SemanticSideEffects::default();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_RESULTS_LIST, SemanticAction::Focus, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.focus, FocusTarget::ResultsList);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SEARCH_INPUT, SemanticAction::Focus, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.focus, FocusTarget::SearchInput);

        // Invoke Sort, Mode, Size Filter, Copy, Reindex, and Queries preset
        fx = SemanticSideEffects::default();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_SORT, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.sort, SortMode::NameAsc);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_MATCH_MODE, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.mode, MatchMode::Exact);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_SIZE_FILTER, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.size_filter, SizeFilter::Over1K);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_REINDEX, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(fx.reindex);

        // Switch to Queries tab and invoke first preset
        fx = SemanticSideEffects::default();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_INSPECTOR_QUERIES, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.inspector_tab, InspectorTab::Queries);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_PRESET_ROW_BASE, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.inspector_tab, InspectorTab::Preview);
        assert!(!st.query.is_empty());

        // Select second visible result row, then Copy Path and Open
        st.clear_all();
        fx = SemanticSideEffects::default();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_RESULT_ROW_BASE + 1, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 1);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_ACTION_COPY, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(fx.copy_selected_path);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_ACTION_OPEN, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(fx.open_selected);

        // Unsupported action on a valid button
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_CLEAR, SemanticAction::SetValue("x"), &mut fx),
            SemanticOutcome::Unsupported
        );

        // Unknown node ID must return NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999999, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::NotFound
        );

        // Action button on empty result set must return NotFound
        st.set_query("nonexistent_match_00000");
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_ACTION_OPEN, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_adjust_regex_and_logger() {
        let layout = Layout::compute();
        let mut st = make_state();
        let mut fx = SemanticSideEffects::default();

        // 1. NID_APP_CTL Command + SetValue fallback
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("mode regex"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.mode, MatchMode::Regex);

        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::SetValue(r"query \.(rs|md)$"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert!(!st.hits.is_empty());
        assert!(st
            .hits
            .iter()
            .all(|h| matches!(st.entries[h.index].ext.as_str(), "rs" | "md")));

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("mode glob"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.mode, MatchMode::Glob);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("clear"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("mode fuzzy"), &mut fx),
            SemanticOutcome::Ok
        );

        // Scope, size, sort, select, pin, copy, open, inspector, preset, reindex
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("scope docs"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.scope, Scope::Docs);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("size 1k"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.size_filter, SizeFilter::Over1K);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("sort size"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.sort, SortMode::SizeDesc);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("clear"), &mut fx),
            SemanticOutcome::Ok
        );

        // 2. Scroll & Adjust on NODE_RESULTS_LIST and toolbar controls
        assert_eq!(
            handle_semantic_act(&mut st, NODE_RESULTS_LIST, SemanticAction::Scroll("down"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.scroll >= 1);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_RESULTS_LIST, SemanticAction::Scroll("top"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_RESULTS_LIST, SemanticAction::Adjust("+3"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 3);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_MATCH_MODE, SemanticAction::Adjust("max"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.mode, MatchMode::Regex);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BTN_MATCH_MODE, SemanticAction::Adjust("min"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.mode, MatchMode::Fuzzy);

        // Pin, copy, open, inspector, preset, reindex, help, schema, status
        for cmd in [
            "pin on",
            "pin off",
            "copy",
            "open",
            "inspector queries",
            "preset 0",
            "reindex",
            "help",
            "schema",
            "status",
        ] {
            fx = SemanticSideEffects::default();
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(cmd), &mut fx),
                SemanticOutcome::Ok,
                "expected Ok for command: {cmd}"
            );
        }

        for bad in ["", "unknown", "scope pluto", "size huge", "sort color", "mode magic", "inspector foo", "preset 99", "select 9999"] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad), &mut fx),
                SemanticOutcome::Unsupported,
                "expected Unsupported for command: {bad}"
            );
        }

        // 3. Logged dispatch + bounded & redacted SemanticLogger contract
        let mut logger = SemanticLogger::new("quickfind");
        let tree_snap = build_semantic_tree(&st, &layout);
        let out = dispatch_action_logged(
            NID_APP_CTL,
            77,
            Some(SemanticAction::SetValue("status")),
            &mut logger,
            1000,
            Some(&tree_snap),
            |nid, act| handle_semantic_act(&mut st, nid, act, &mut fx),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_file() {
        let layout = Layout::compute();
        let st = make_state();
        let json = schema_json(&st, &layout);
        assert!(json.len() <= SCHEMA_JSON_MAX, "schema exceeds 8 KiB: {}", json.len());
        assert!(json.contains("\"app_id\":\"quickfind\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing verb {}", cmd.verb);
        }
        let on_disk = include_str!("../semantic.schema.json").trim();
        assert!(on_disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(on_disk, json, "semantic.schema.json must match schema_json(&default_state, &layout)");
    }
}
