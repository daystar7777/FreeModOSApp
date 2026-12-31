//! CiteVault — Pure-integer academic library state controller, search/sort engine,
//! tag facets, clipboard copy pipeline, and 24-level Undo/Redo stack.

use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};
use app_semantic::{LogActor, SemanticLogger};
use studio_io::FsBackend;

use crate::bib::serialize_bibtex_entry;
use crate::citation::{format_citation, format_latex_cite};
use crate::export::{
    read_references_file, write_bibtex_file, write_markdown_file, write_pdf_file, write_ris_file,
    DEFAULT_BIB_PATH, DEFAULT_MD_PATH, DEFAULT_PDF_PATH, DEFAULT_RIS_PATH,
};
use crate::layout::{POPULAR_TAG_SLOTS, VISIBLE_PAPER_ROWS};
use crate::model::{
    CitationStyle, Collection, EntryType, FocusField, InspectorTab, PaperEntry, ReadStatus,
    SortOrder, SourceFormat,
};
use crate::ris::serialize_ris_entry;
use crate::showcase::build_showcase_library;

pub const MAX_UNDO: usize = 24;

#[cfg(target_os = "none")]
#[inline]
fn now_ms() -> u64 {
    userlib::syscall::clock_ns() / 1_000_000
}

#[cfg(not(target_os = "none"))]
#[inline]
fn now_ms() -> u64 {
    0
}

#[derive(Debug, Clone)]
struct LibrarySnapshot {
    entries: Vec<PaperEntry>,
    selected_id: Option<u32>,
    next_id: u32,
}

#[derive(Debug, Clone)]
pub struct CiteDocument {
    pub entries: Vec<PaperEntry>,
    pub next_id: u32,
    pub filtered_indices: Vec<usize>,
    pub selected_id: Option<u32>,
    pub list_scroll: usize,

    pub collection: Collection,
    pub status_filter: Option<ReadStatus>,
    pub tag_filter: Option<String>,
    pub search_query: String,
    pub sort_order: SortOrder,
    pub citation_style: CitationStyle,
    pub inspector_tab: InspectorTab,
    pub source_format: SourceFormat,
    pub focus: FocusField,

    pub file_path: String,
    pub popular_tags: Vec<(String, usize)>,
    pub last_copied: String,
    pub pending_clipboard: Option<String>,
    pub status: String,
    pub sem_log: SemanticLogger,

    undo_stack: Vec<LibrarySnapshot>,
    redo_stack: Vec<LibrarySnapshot>,
    edit_snapshot_taken: bool,
}

impl CiteDocument {
    pub fn new() -> Self {
        let entries = build_showcase_library();
        let next_id = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let mut doc = Self {
            entries,
            next_id,
            filtered_indices: Vec::new(),
            selected_id: Some(1), // Pre-select "Attention Is All You Need"
            list_scroll: 0,
            collection: Collection::All,
            status_filter: None,
            tag_filter: None,
            search_query: String::new(),
            sort_order: SortOrder::YearDesc,
            citation_style: CitationStyle::Apa7,
            inspector_tab: InspectorTab::Citation,
            source_format: SourceFormat::BibTex,
            focus: FocusField::None,
            file_path: String::from(DEFAULT_BIB_PATH),
            popular_tags: Vec::new(),
            last_copied: String::new(),
            pending_clipboard: None,
            status: String::from(
                "CiteVault ready — 8 CS & AI papers loaded | APA 7th / BibTeX / RIS / PDF",
            ),
            sem_log: SemanticLogger::new("citevault"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            edit_snapshot_taken: false,
        };
        doc.recompute();
        doc.ensure_selected_visible();
        doc
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn reset_edit_batch(&mut self) {
        self.edit_snapshot_taken = false;
    }

    fn capture_snapshot(&self) -> LibrarySnapshot {
        LibrarySnapshot {
            entries: self.entries.clone(),
            selected_id: self.selected_id,
            next_id: self.next_id,
        }
    }

    fn push_undo(&mut self) {
        let snap = self.capture_snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
        self.edit_snapshot_taken = false;
    }

    pub fn ensure_edit_undo(&mut self) {
        if !self.edit_snapshot_taken {
            self.push_undo();
            self.edit_snapshot_taken = true;
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        let cur = self.capture_snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.entries = prev.entries;
        self.selected_id = prev.selected_id;
        self.next_id = prev.next_id;
        self.edit_snapshot_taken = false;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Undid change ({} undo left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        let cur = self.capture_snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.entries = next.entries;
        self.selected_id = next.selected_id;
        self.next_id = next.next_id;
        self.edit_snapshot_taken = false;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Redid change ({} redo left)", self.redo_stack.len());
        true
    }

    pub fn recompute(&mut self) {
        // 1. Rebuild popular tags sorted by count desc, then name asc
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for e in &self.entries {
            for t in &e.tags {
                *counts.entry(t.clone()).or_insert(0) += 1;
            }
        }
        let mut tag_vec: Vec<(String, usize)> = counts.into_iter().collect();
        tag_vec.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        tag_vec.truncate(POPULAR_TAG_SLOTS);
        self.popular_tags = tag_vec;

        // 2. Filter entries by collection, reading status, tag, and search query
        let q = self.search_query.trim().to_ascii_lowercase();
        let tokens: Vec<&str> = q.split_whitespace().collect();

        let mut matched: Vec<usize> = Vec::with_capacity(self.entries.len());
        for (idx, e) in self.entries.iter().enumerate() {
            if !e.matches_collection(self.collection) {
                continue;
            }
            if let Some(st) = self.status_filter {
                if e.status != st {
                    continue;
                }
            }
            if let Some(ref tf) = self.tag_filter {
                if !e.tags.iter().any(|t| t.eq_ignore_ascii_case(tf)) {
                    continue;
                }
            }
            if !tokens.is_empty() {
                let hay = format!(
                    "{} {} {} {} {} {} {} {}",
                    e.citekey,
                    e.display_title(),
                    e.authors,
                    e.display_venue(),
                    e.year,
                    e.doi,
                    e.tags.join(" "),
                    e.notes
                )
                .to_ascii_lowercase();
                if !tokens.iter().all(|tok| hay.contains(tok)) {
                    continue;
                }
            }
            matched.push(idx);
        }

        // 3. Sort matched indices
        let entries = &self.entries;
        match self.sort_order {
            SortOrder::YearDesc => {
                matched.sort_by(|&a, &b| {
                    entries[b]
                        .year
                        .cmp(&entries[a].year)
                        .then_with(|| {
                            entries[a]
                                .display_title()
                                .to_ascii_lowercase()
                                .cmp(&entries[b].display_title().to_ascii_lowercase())
                        })
                        .then_with(|| entries[a].id.cmp(&entries[b].id))
                });
            }
            SortOrder::AuthorAsc => {
                matched.sort_by(|&a, &b| {
                    entries[a]
                        .first_author_sort_key()
                        .cmp(&entries[b].first_author_sort_key())
                        .then_with(|| entries[b].year.cmp(&entries[a].year))
                        .then_with(|| entries[a].id.cmp(&entries[b].id))
                });
            }
            SortOrder::TitleAsc => {
                matched.sort_by(|&a, &b| {
                    entries[a]
                        .display_title()
                        .to_ascii_lowercase()
                        .cmp(&entries[b].display_title().to_ascii_lowercase())
                        .then_with(|| entries[b].year.cmp(&entries[a].year))
                        .then_with(|| entries[a].id.cmp(&entries[b].id))
                });
            }
        }

        self.filtered_indices = matched;

        // 4. Keep selection valid within filtered list
        let still_visible = self
            .selected_id
            .map(|sid| {
                self.filtered_indices
                    .iter()
                    .any(|&idx| self.entries[idx].id == sid)
            })
            .unwrap_or(false);
        if !still_visible {
            self.selected_id = self
                .filtered_indices
                .first()
                .map(|&idx| self.entries[idx].id);
        }

        // 5. Clamp scroll
        let max_scroll = self.filtered_indices.len().saturating_sub(VISIBLE_PAPER_ROWS);
        if self.list_scroll > max_scroll {
            self.list_scroll = max_scroll;
        }
    }

    pub fn ensure_selected_visible(&mut self) {
        let Some(sid) = self.selected_id else {
            return;
        };
        let Some(pos) = self
            .filtered_indices
            .iter()
            .position(|&idx| self.entries[idx].id == sid)
        else {
            return;
        };
        if pos < self.list_scroll {
            self.list_scroll = pos;
        } else if pos >= self.list_scroll + VISIBLE_PAPER_ROWS {
            self.list_scroll = pos + 1 - VISIBLE_PAPER_ROWS;
        }
    }

    pub fn visible_rows_count(&self) -> usize {
        self.filtered_indices
            .len()
            .saturating_sub(self.list_scroll)
            .min(VISIBLE_PAPER_ROWS)
    }

    pub fn visible_entry_at(&self, row: usize) -> Option<&PaperEntry> {
        let idx = *self.filtered_indices.get(self.list_scroll + row)?;
        self.entries.get(idx)
    }

    pub fn selected_entry(&self) -> Option<&PaperEntry> {
        let sid = self.selected_id?;
        self.entries.iter().find(|e| e.id == sid)
    }

    pub fn selected_entry_mut(&mut self) -> Option<&mut PaperEntry> {
        let sid = self.selected_id?;
        self.entries.iter_mut().find(|e| e.id == sid)
    }

    /// 1-based reference index of the selected entry in the filtered view (used by IEEE `[n]`).
    pub fn selected_ref_number(&self) -> usize {
        let Some(sid) = self.selected_id else {
            return 1;
        };
        self.filtered_indices
            .iter()
            .position(|&idx| self.entries[idx].id == sid)
            .map(|p| p + 1)
            .unwrap_or(1)
    }

    pub fn selected_citation_text(&self) -> String {
        match self.selected_entry() {
            Some(e) => format_citation(e, self.citation_style, self.selected_ref_number()),
            None => String::from("No reference selected."),
        }
    }

    pub fn selected_source_text(&self) -> String {
        match self.selected_entry() {
            Some(e) => match self.source_format {
                SourceFormat::BibTex => serialize_bibtex_entry(e),
                SourceFormat::Ris => serialize_ris_entry(e),
            },
            None => String::from("% Select a reference to inspect BibTeX/RIS source"),
        }
    }

    pub fn selected_ris_text(&self) -> String {
        match self.selected_entry() {
            Some(e) => serialize_ris_entry(e),
            None => String::from("TY  - GEN\nER  -\n"),
        }
    }

    pub fn collection_count(&self, col: Collection) -> usize {
        self.entries.iter().filter(|e| e.matches_collection(col)).count()
    }

    pub fn status_count(&self, st: ReadStatus) -> usize {
        self.entries.iter().filter(|e| e.status == st).count()
    }

    pub fn starred_count(&self) -> usize {
        self.entries.iter().filter(|e| e.starred).count()
    }

    pub fn select_visible_row(&mut self, row: usize) -> bool {
        if let Some(entry) = self.visible_entry_at(row) {
            let id = entry.id;
            let key = entry.citekey.clone();
            self.selected_id = Some(id);
            self.edit_snapshot_taken = false;
            self.status = format!("Selected @{key}");
            true
        } else {
            false
        }
    }

    pub fn move_selection(&mut self, delta: i32) -> bool {
        if self.filtered_indices.is_empty() {
            return false;
        }
        let cur = self
            .selected_id
            .and_then(|sid| {
                self.filtered_indices
                    .iter()
                    .position(|&idx| self.entries[idx].id == sid)
            })
            .unwrap_or(0) as i32;
        let next = (cur + delta).clamp(0, (self.filtered_indices.len() - 1) as i32) as usize;
        let next_id = self.entries[self.filtered_indices[next]].id;
        if self.selected_id != Some(next_id) {
            self.selected_id = Some(next_id);
            self.edit_snapshot_taken = false;
            self.ensure_selected_visible();
            if let Some(e) = self.selected_entry() {
                self.status = format!("Selected @{}", e.citekey);
            }
            return true;
        }
        false
    }

    pub fn scroll_list(&mut self, delta: i32) -> bool {
        let max_scroll = self.filtered_indices.len().saturating_sub(VISIBLE_PAPER_ROWS);
        let next = (self.list_scroll as i32 + delta).clamp(0, max_scroll as i32) as usize;
        if next != self.list_scroll {
            self.list_scroll = next;
            true
        } else {
            false
        }
    }

    pub fn set_collection(&mut self, col: Collection) {
        self.collection = col;
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!(
            "Collection: {} ({} papers)",
            col.label(),
            self.filtered_indices.len()
        );
    }

    pub fn set_status_filter(&mut self, st: Option<ReadStatus>) {
        self.status_filter = st;
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        let lbl = st.map(|s| s.label()).unwrap_or("All");
        self.status = format!(
            "Status filter: {lbl} ({} papers)",
            self.filtered_indices.len()
        );
    }

    pub fn toggle_tag_slot(&mut self, slot: usize) -> bool {
        let Some((tag, _)) = self.popular_tags.get(slot).cloned() else {
            return false;
        };
        if self.tag_filter.as_deref() == Some(tag.as_str()) {
            self.tag_filter = None;
            self.status = String::from("Cleared tag filter");
        } else {
            self.tag_filter = Some(tag.clone());
            self.status = format!("Filtered by tag #{tag}");
        }
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        true
    }

    pub fn set_search_query(&mut self, q: &str) {
        self.search_query = String::from(q);
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        if self.search_query.is_empty() {
            self.status = format!("Showing {} papers", self.filtered_indices.len());
        } else {
            self.status = format!(
                "Search '{}': {} match(es)",
                self.search_query,
                self.filtered_indices.len()
            );
        }
    }

    pub fn clear_all_filters(&mut self) {
        self.collection = Collection::All;
        self.status_filter = None;
        self.tag_filter = None;
        self.search_query.clear();
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Filters reset ({} papers)", self.filtered_indices.len());
    }

    pub fn set_sort_order(&mut self, order: SortOrder) {
        self.sort_order = order;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Sorted by {}", order.label());
    }

    pub fn set_citation_style(&mut self, style: CitationStyle) {
        self.citation_style = style;
        self.status = format!("Citation style: {}", style.full_label());
    }

    pub fn add_new_entry(&mut self) -> u32 {
        self.push_undo();
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let target_col = match self.collection {
            Collection::AiLlms => Collection::AiLlms,
            Collection::Security => Collection::Security,
            _ => Collection::OsSystems,
        };
        let entry = PaperEntry {
            id,
            entry_type: EntryType::Article,
            citekey: format!("author2025paper{id}"),
            title: format!("Untitled Research Paper #{id}"),
            authors: String::from("Doe, Jane and Smith, Alex"),
            venue: String::from("Journal of Computer Systems"),
            year: 2025,
            volume: String::from("1"),
            pages: String::from("1-12"),
            doi: String::new(),
            url: String::new(),
            abstract_text: String::from("Enter paper abstract here."),
            tags: alloc::vec![String::from("research")],
            collection: target_col,
            status: ReadStatus::Unread,
            starred: self.collection == Collection::Starred,
            notes: String::new(),
        };
        self.entries.push(entry);
        self.selected_id = Some(id);
        self.inspector_tab = InspectorTab::Edit;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Added new entry @author2025paper{id}");
        id
    }

    pub fn duplicate_selected(&mut self) -> bool {
        let Some(orig) = self.selected_entry().cloned() else {
            self.status = String::from("No entry selected to duplicate");
            return false;
        };
        self.push_undo();
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let mut copy = orig;
        copy.id = id;
        copy.citekey = format!("{}_copy", copy.citekey);
        copy.title = format!("{} (Copy)", copy.title);
        let key = copy.citekey.clone();
        self.entries.push(copy);
        self.selected_id = Some(id);
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Duplicated as @{key}");
        true
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(sid) = self.selected_id else {
            self.status = String::from("No entry selected to delete");
            return false;
        };
        let Some(pos) = self.entries.iter().position(|e| e.id == sid) else {
            return false;
        };
        self.push_undo();
        let removed = self.entries.remove(pos);
        self.selected_id = None;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Deleted @{} (Ctrl+Z to undo)", removed.citekey);
        true
    }

    pub fn toggle_star_selected(&mut self) -> bool {
        if self.selected_entry().is_none() {
            return false;
        }
        self.push_undo();
        let (starred, key) = if let Some(e) = self.selected_entry_mut() {
            e.starred = !e.starred;
            (e.starred, e.citekey.clone())
        } else {
            return false;
        };
        self.recompute();
        self.ensure_selected_visible();
        self.status = if starred {
            format!("Starred @{key}")
        } else {
            format!("Unstarred @{key}")
        };
        true
    }

    pub fn cycle_status_selected(&mut self) -> bool {
        if self.selected_entry().is_none() {
            return false;
        }
        self.push_undo();
        let (st, key) = if let Some(e) = self.selected_entry_mut() {
            e.status = e.status.next();
            (e.status, e.citekey.clone())
        } else {
            return false;
        };
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("@{key} status -> {}", st.label());
        true
    }

    pub fn cycle_type_selected(&mut self) -> bool {
        if self.selected_entry().is_none() {
            return false;
        }
        self.push_undo();
        let (ty, key) = if let Some(e) = self.selected_entry_mut() {
            e.entry_type = e.entry_type.next();
            (e.entry_type, e.citekey.clone())
        } else {
            return false;
        };
        self.status = format!("@{key} type -> {}", ty.short_label());
        true
    }

    pub fn cycle_collection_selected(&mut self) -> bool {
        if self.selected_entry().is_none() {
            return false;
        }
        self.push_undo();
        let (col, key) = if let Some(e) = self.selected_entry_mut() {
            e.collection = e.collection.next_assignable();
            (e.collection, e.citekey.clone())
        } else {
            return false;
        };
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("@{key} collection -> {}", col.label());
        true
    }

    pub fn auto_citekey_selected(&mut self) -> bool {
        if self.selected_entry().is_none() {
            return false;
        }
        self.push_undo();
        let new_key = if let Some(e) = self.selected_entry_mut() {
            let k = e.generate_citekey();
            e.citekey = k.clone();
            k
        } else {
            return false;
        };
        self.status = format!("Citekey regenerated -> @{new_key}");
        true
    }

    pub fn clear_notes_selected(&mut self) -> bool {
        if self.selected_entry().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(e) = self.selected_entry_mut() {
            e.notes.clear();
        }
        self.status = String::from("Cleared reading notes");
        true
    }

    pub fn update_selected_field(&mut self, field: FocusField, value: &str) -> bool {
        if self.selected_entry().is_none() {
            return false;
        }
        self.push_undo();
        let ok = if let Some(e) = self.selected_entry_mut() {
            match field {
                FocusField::EditCitekey => e.citekey = value.trim().to_string(),
                FocusField::EditTitle => e.title = value.to_string(),
                FocusField::EditAuthors => e.authors = value.to_string(),
                FocusField::EditVenue => e.venue = value.to_string(),
                FocusField::EditYear => {
                    e.year = value.trim().parse::<u16>().unwrap_or(0);
                }
                FocusField::EditVolume => e.volume = value.trim().to_string(),
                FocusField::EditPages => e.pages = value.trim().to_string(),
                FocusField::EditDoi => e.doi = value.trim().to_string(),
                FocusField::EditUrl => e.url = value.trim().to_string(),
                FocusField::EditTags => e.set_tags_from_csv(value),
                FocusField::EditAbstract => e.abstract_text = value.to_string(),
                FocusField::EditNotes => e.notes = value.to_string(),
                _ => return false,
            }
            true
        } else {
            false
        };
        if ok {
            self.recompute();
            self.ensure_selected_visible();
            self.status = String::from("Updated entry field");
        }
        ok
    }

    pub fn copy_formatted_citation(&mut self) -> Option<String> {
        let entry = self.selected_entry()?;
        let text = format_citation(entry, self.citation_style, self.selected_ref_number());
        self.last_copied = text.clone();
        self.pending_clipboard = Some(text.clone());
        self.status = format!("Copied {} citation to clipboard", self.citation_style.full_label());
        Some(text)
    }

    pub fn copy_latex_cite(&mut self) -> Option<String> {
        let entry = self.selected_entry()?;
        let text = format_latex_cite(entry);
        self.last_copied = text.clone();
        self.pending_clipboard = Some(text.clone());
        self.status = format!("Copied {text} to clipboard");
        Some(text)
    }

    pub fn copy_bibtex_entry(&mut self) -> Option<String> {
        let (text, key) = {
            let entry = self.selected_entry()?;
            (serialize_bibtex_entry(entry), entry.citekey.clone())
        };
        self.last_copied = text.clone();
        self.pending_clipboard = Some(text.clone());
        self.status = format!("Copied BibTeX @{key} to clipboard");
        Some(text)
    }

    pub fn copy_ris_entry(&mut self) -> Option<String> {
        let (text, key) = {
            let entry = self.selected_entry()?;
            (serialize_ris_entry(entry), entry.citekey.clone())
        };
        self.last_copied = text.clone();
        self.pending_clipboard = Some(text.clone());
        self.status = format!("Copied RIS @{key} to clipboard");
        Some(text)
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        self.entries = build_showcase_library();
        self.next_id = self.entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        self.collection = Collection::All;
        self.status_filter = None;
        self.tag_filter = None;
        self.search_query.clear();
        self.selected_id = Some(1);
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        self.status = String::from("Reloaded 8-paper CS & AI Systems showcase library");
    }

    pub fn filtered_entries_refs(&self) -> Vec<&PaperEntry> {
        self.filtered_indices
            .iter()
            .filter_map(|&idx| self.entries.get(idx))
            .collect()
    }

    pub fn export_bibtex_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let path = if self.file_path.trim().to_ascii_lowercase().ends_with(".bib") {
            self.file_path.trim().to_string()
        } else {
            String::from(DEFAULT_BIB_PATH)
        };
        let bytes = match write_bibtex_file(fs, &path, &self.entries) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.bib", &path, &e);
                return Err(e);
            }
        };
        self.status = format!(
            "Exported {} entries to {} ({} B)",
            self.entries.len(),
            path,
            bytes
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.bib",
            &path,
            &format!("{} entries {}B", self.entries.len(), bytes),
        );
        Ok(bytes)
    }

    pub fn export_ris_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let path = if self.file_path.trim().to_ascii_lowercase().ends_with(".ris") {
            self.file_path.trim().to_string()
        } else {
            String::from(DEFAULT_RIS_PATH)
        };
        let bytes = match write_ris_file(fs, &path, &self.entries) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.ris", &path, &e);
                return Err(e);
            }
        };
        self.status = format!(
            "Exported {} entries to {} ({} B)",
            self.entries.len(),
            path,
            bytes
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.ris",
            &path,
            &format!("{} entries {}B", self.entries.len(), bytes),
        );
        Ok(bytes)
    }

    pub fn export_markdown_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let refs = self.filtered_entries_refs();
        let count = refs.len();
        let bytes = match write_markdown_file(fs, DEFAULT_MD_PATH, &refs, self.citation_style, self.collection) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.md", DEFAULT_MD_PATH, &e);
                return Err(e);
            }
        };
        self.status = format!(
            "Exported {} refs ({}) to {} ({} B)",
            count,
            self.citation_style.short_label(),
            DEFAULT_MD_PATH,
            bytes
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.md",
            DEFAULT_MD_PATH,
            &format!("{} refs {}B", count, bytes),
        );
        Ok(bytes)
    }

    pub fn export_pdf_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let refs = self.filtered_entries_refs();
        let count = refs.len();
        let bytes = match write_pdf_file(fs, DEFAULT_PDF_PATH, &refs, self.citation_style, self.collection) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.pdf", DEFAULT_PDF_PATH, &e);
                return Err(e);
            }
        };
        self.status = format!(
            "Exported A4 PDF ({} refs, {}) to {} ({} B)",
            count,
            self.citation_style.short_label(),
            DEFAULT_PDF_PATH,
            bytes
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.pdf",
            DEFAULT_PDF_PATH,
            &format!("{} refs {}B", count, bytes),
        );
        Ok(bytes)
    }

    pub fn import_from_fs<F: FsBackend>(&mut self, fs: &F) -> Result<usize, String> {
        let path = self.file_path.trim().to_string();
        if path.is_empty() {
            self.sem_log.log_error(now_ms(), 0, "import", "", "File path is empty");
            return Err(String::from("File path is empty"));
        }
        let (imported, fmt_name) = match read_references_file(fs, &path, self.next_id) {
            Ok(v) => v,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "import", &path, &e);
                return Err(e);
            }
        };
        let count = imported.len();
        self.push_undo();

        let mut added = 0usize;
        let mut updated = 0usize;
        for mut item in imported {
            if let Some(existing) = self
                .entries
                .iter_mut()
                .find(|e| e.citekey.eq_ignore_ascii_case(&item.citekey))
            {
                item.id = existing.id;
                item.starred = existing.starred || item.starred;
                if item.notes.is_empty() {
                    item.notes = existing.notes.clone();
                }
                *existing = item;
                updated += 1;
            } else {
                item.id = self.next_id;
                self.next_id = self.next_id.saturating_add(1);
                self.selected_id = Some(item.id);
                self.entries.push(item);
                added += 1;
            }
        }
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!(
            "Imported {count} {fmt_name} entries from {path} (+{added} new, {updated} updated)"
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "import",
            &path,
            &format!("{count} {fmt_name} (+{added} new, {updated} upd)"),
        );
        Ok(count)
    }

    pub fn import_inline_bibtex(&mut self, raw_bib: &str) -> usize {
        let imported = crate::bib::parse_bibtex(raw_bib, self.next_id);
        let count = imported.len();
        if count == 0 {
            return 0;
        }
        self.push_undo();
        let mut added = 0usize;
        let mut updated = 0usize;
        for mut item in imported {
            if let Some(existing) = self
                .entries
                .iter_mut()
                .find(|e| e.citekey.eq_ignore_ascii_case(&item.citekey))
            {
                item.id = existing.id;
                item.starred = existing.starred || item.starred;
                if item.notes.is_empty() {
                    item.notes = existing.notes.clone();
                }
                *existing = item;
                updated += 1;
            } else {
                item.id = self.next_id;
                self.next_id = self.next_id.saturating_add(1);
                self.selected_id = Some(item.id);
                self.entries.push(item);
                added += 1;
            }
        }
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Imported {count} inline BibTeX (+{added} new, {updated} updated)");
        count
    }
}
