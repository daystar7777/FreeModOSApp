//! CiteVault — OS-Native Semantic Control v3 tree builder (`<= 96` nodes,
//! strictly in-bounds & pairwise non-overlapping `Rect`s), command schema, and
//! `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::CiteDocument;
use crate::layout::{self, POPULAR_TAG_SLOTS, STATUS_RECT};
use crate::model::{
    CitationStyle, Collection, EntryType, FocusField, InspectorTab, ReadStatus, SortOrder,
    SourceFormat,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
pub const NID_PATH_INPUT: u32 = 10;
pub const NID_IMPORT_FILE: u32 = 11;
pub const NID_EXPORT_BIB: u32 = 12;
pub const NID_EXPORT_RIS: u32 = 13;
pub const NID_EXPORT_MD: u32 = 14;
pub const NID_EXPORT_PDF: u32 = 15;
pub const NID_ADD_ENTRY: u32 = 16;
pub const NID_DUP_ENTRY: u32 = 17;
pub const NID_DEL_ENTRY: u32 = 18;
pub const NID_UNDO: u32 = 19;
pub const NID_REDO: u32 = 20;
pub const NID_COPY_CITE: u32 = 21;
pub const NID_COPY_LATEX: u32 = 22;
pub const NID_RELOAD_DEMO: u32 = 23;

pub const NID_COL_BASE: u32 = 25; // 25..=29 (5 collections)
pub const NID_STATUS_FILTER_BASE: u32 = 30; // 30..=33 (All, Unread, Reading, Done)
pub const NID_TAG_SLOT_BASE: u32 = 34; // 34..=39 (up to 6 popular tags)
pub const NID_CLEAR_FILTERS: u32 = 40;
pub const NID_LIBRARY_STATS: u32 = 41;

pub const NID_SEARCH_INPUT: u32 = 42;
pub const NID_CLEAR_SEARCH: u32 = 43;
pub const NID_SORT_BASE: u32 = 44; // 44..=46 (Year Desc, Author A-Z, Title A-Z)
pub const NID_SCROLL_UP: u32 = 47;
pub const NID_SCROLL_DOWN: u32 = 48;
pub const NID_PAPER_LIST: u32 = 49; // ScrollArea parent for visible paper rows
pub const NID_PAPER_ROW_BASE: u32 = 50; // 50..=57 (up to 8 visible paper rows)

pub const NID_TAB_CITE: u32 = 60;
pub const NID_TAB_EDIT: u32 = 61;
pub const NID_TAB_NOTES: u32 = 62;
pub const NID_TOGGLE_STAR: u32 = 63;
pub const NID_CYCLE_STATUS: u32 = 64;
pub const NID_CYCLE_TYPE: u32 = 65;
pub const NID_CYCLE_COL: u32 = 66;

// Citation Tab nodes
pub const NID_SELECTED_META: u32 = 68;
pub const NID_STYLE_BASE: u32 = 70; // 70..=74 (APA 7, IEEE, MLA 9, Chicago, Nature)
pub const NID_CITATION_PREVIEW: u32 = 75;
pub const NID_SOURCE_BIB: u32 = 76;
pub const NID_SOURCE_RIS: u32 = 77;
pub const NID_SOURCE_PREVIEW: u32 = 78;

// Edit Tab nodes
pub const NID_EDIT_CITEKEY: u32 = 80;
pub const NID_EDIT_TITLE: u32 = 81;
pub const NID_EDIT_AUTHORS: u32 = 82;
pub const NID_EDIT_VENUE: u32 = 83;
pub const NID_EDIT_YEAR: u32 = 84;
pub const NID_EDIT_VOLUME: u32 = 85;
pub const NID_EDIT_PAGES: u32 = 86;
pub const NID_EDIT_DOI: u32 = 87;
pub const NID_EDIT_URL: u32 = 88;
pub const NID_EDIT_TAGS: u32 = 89;
pub const NID_EDIT_ABSTRACT: u32 = 90;
pub const NID_AUTO_CITEKEY: u32 = 91;
pub const NID_COPY_BIB: u32 = 92;

// Notes Tab nodes
pub const NID_ABSTRACT_BOX: u32 = 94;
pub const NID_EDIT_NOTES: u32 = 95;
pub const NID_CLEAR_NOTES: u32 = 96;
pub const NID_COPY_RIS: u32 = 97;
pub const NID_COPY_BIB_NOTES: u32 = 98;
pub const NID_RIS_PREVIEW: u32 = 99;

pub const NID_STATUS: u32 = 120;

/// Complete declarative Semantic Control v3 command surface for CiteVault.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "search",
        args: "[query]",
        summary: "Search author, title, year, DOI, tag",
    },
    CommandSpec {
        verb: "collection",
        args: "<all|ai|os|security|starred>",
        summary: "Filter by collection",
    },
    CommandSpec {
        verb: "filter.status",
        args: "<all|unread|reading|done>",
        summary: "Filter by reading status",
    },
    CommandSpec {
        verb: "filter.tag",
        args: "<tag|clear>",
        summary: "Filter by tag or clear",
    },
    CommandSpec {
        verb: "filter.clear",
        args: "",
        summary: "Reset all filters",
    },
    CommandSpec {
        verb: "sort",
        args: "<year|author|title>",
        summary: "Sort paper list",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll paper list",
    },
    CommandSpec {
        verb: "select",
        args: "<citekey|id|row|next|prev>",
        summary: "Select reference",
    },
    CommandSpec {
        verb: "tab",
        args: "<cite|edit|notes>",
        summary: "Switch inspector tab",
    },
    CommandSpec {
        verb: "style",
        args: "<apa|ieee|mla|chicago|nature>",
        summary: "Set citation style",
    },
    CommandSpec {
        verb: "source",
        args: "<bib|ris>",
        summary: "Switch BibTeX/RIS view",
    },
    CommandSpec {
        verb: "add",
        args: "[title=<T> authors=<A> year=<N> type=<T>]",
        summary: "Add new reference",
    },
    CommandSpec {
        verb: "duplicate",
        args: "",
        summary: "Duplicate selected entry",
    },
    CommandSpec {
        verb: "delete",
        args: "",
        summary: "Delete selected entry",
    },
    CommandSpec {
        verb: "edit",
        args: "<field> <value>",
        summary: "Edit entry field",
    },
    CommandSpec {
        verb: "star",
        args: "[on|off|toggle]",
        summary: "Star/unstar paper",
    },
    CommandSpec {
        verb: "status.set",
        args: "<unread|reading|done|next>",
        summary: "Set reading status",
    },
    CommandSpec {
        verb: "type.set",
        args: "<article|inproceedings|book|misc|next>",
        summary: "Set entry type",
    },
    CommandSpec {
        verb: "assign",
        args: "<ai|os|security|next>",
        summary: "Assign collection",
    },
    CommandSpec {
        verb: "citekey.auto",
        args: "",
        summary: "Auto-generate citekey",
    },
    CommandSpec {
        verb: "notes.clear",
        args: "",
        summary: "Clear reading notes",
    },
    CommandSpec {
        verb: "copy",
        args: "<cite|latex|bib|ris>",
        summary: "Copy cite, LaTeX, BibTeX, RIS",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "path",
        args: "<filepath>",
        summary: "Set .bib/.ris file path",
    },
    CommandSpec {
        verb: "import",
        args: "[filepath]",
        summary: "Import .bib or .ris file",
    },
    CommandSpec {
        verb: "import.bib",
        args: "<raw BibTeX>",
        summary: "Import inline BibTeX",
    },
    CommandSpec {
        verb: "export",
        args: "<bib|ris|md|pdf>",
        summary: "Export BibTeX, RIS, MD, PDF",
    },
    CommandSpec {
        verb: "reload",
        args: "",
        summary: "Reload showcase library",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List CiteVault commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh library status",
    },
];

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

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`
/// (used when bridging `dispatch_semantic_act_logged` with `CiteDocument.sem_log`).
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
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
    }
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for CiteVault.
pub fn schema_json(doc: &CiteDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("citevault", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the deterministic, bounded (`<= 96` nodes, strictly in-bounds and
/// pairwise non-overlapping) OS-Native Semantic Control v3 tree for CiteVault.
pub fn build_semantic_tree(doc: &CiteDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected_entry().is_some();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let sel_key = doc
        .selected_entry()
        .map(|e| e.citekey.as_str())
        .unwrap_or("none");
    let ctl_summary = format!(
        "{}/{} refs | {} | @{} | {}",
        doc.filtered_indices.len(),
        doc.entries.len(),
        doc.citation_style.short_label(),
        sel_key,
        doc.status
    );
    tree.app_control(layout::APP_CONTROL_RECT, "CiteVault Control", &ctl_summary);

    // 1. Top Toolbar (14 interactive controls)
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "BibTeX or RIS File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );
    tree.button(
        NID_IMPORT_FILE,
        layout::import_file_rect(),
        "Import .bib/.ris File",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_BIB,
        layout::export_bib_rect(),
        "Export BibTeX Database (.bib)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_RIS,
        layout::export_ris_rect(),
        "Export RIS Database (.ris)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_MD,
        layout::export_md_rect(),
        "Export Bibliography Markdown (.md)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PDF,
        layout::export_pdf_rect(),
        "Export Printable A4 Bibliography PDF",
        true,
        false,
    );
    tree.button(
        NID_ADD_ENTRY,
        layout::add_entry_rect(),
        "Add New Paper Entry (Ctrl+N)",
        true,
        false,
    );
    tree.button(
        NID_DUP_ENTRY,
        layout::dup_entry_rect(),
        "Duplicate Selected Entry (Ctrl+D)",
        has_sel,
        false,
    );
    tree.button(
        NID_DEL_ENTRY,
        layout::del_entry_rect(),
        "Delete Selected Entry (Del)",
        has_sel,
        false,
    );
    tree.button(
        NID_UNDO,
        layout::undo_rect(),
        "Undo (Ctrl+Z)",
        doc.can_undo(),
        false,
    );
    tree.button(
        NID_REDO,
        layout::redo_rect(),
        "Redo (Ctrl+Y)",
        doc.can_redo(),
        false,
    );
    tree.button(
        NID_COPY_CITE,
        layout::copy_cite_rect(),
        "Copy Formatted Citation (Ctrl+C)",
        has_sel,
        false,
    );
    tree.button(
        NID_COPY_LATEX,
        layout::copy_latex_rect(),
        "Copy LaTeX \\cite{key}",
        has_sel,
        false,
    );
    tree.button(
        NID_RELOAD_DEMO,
        layout::reload_demo_rect(),
        "Reload 8-Paper CS & AI Library",
        true,
        false,
    );

    // 2. Left Sidebar (10-16 interactive controls + 1 summary label)
    for (i, col) in Collection::SIDEBAR.iter().copied().enumerate() {
        let lbl = format!("Collection: {} ({})", col.label(), doc.collection_count(col));
        tree.button(
            NID_COL_BASE + i as u32,
            layout::col_btn_rect(i),
            &lbl,
            true,
            doc.collection == col,
        );
    }

    let st_items: [(&str, Option<ReadStatus>, usize); 4] = [
        ("Status Filter: All", None, doc.entries.len()),
        (
            "Status Filter: Unread",
            Some(ReadStatus::Unread),
            doc.status_count(ReadStatus::Unread),
        ),
        (
            "Status Filter: Reading",
            Some(ReadStatus::Reading),
            doc.status_count(ReadStatus::Reading),
        ),
        (
            "Status Filter: Done",
            Some(ReadStatus::Done),
            doc.status_count(ReadStatus::Done),
        ),
    ];
    for (i, (name, filt, count)) in st_items.iter().enumerate() {
        let lbl = format!("{name} ({count})");
        tree.button(
            NID_STATUS_FILTER_BASE + i as u32,
            layout::status_filter_rect(i),
            &lbl,
            true,
            doc.status_filter == *filt,
        );
    }

    let tag_n = doc.popular_tags.len().min(POPULAR_TAG_SLOTS);
    for i in 0..tag_n {
        let (ref tag, cnt) = doc.popular_tags[i];
        let active = doc
            .tag_filter
            .as_deref()
            .map(|t| t.eq_ignore_ascii_case(tag))
            .unwrap_or(false);
        let lbl = format!("Tag #{tag} ({cnt})");
        tree.checkbox(
            NID_TAG_SLOT_BASE + i as u32,
            layout::tag_slot_rect(i),
            &lbl,
            active,
            true,
        );
    }

    tree.button(
        NID_CLEAR_FILTERS,
        layout::clear_filters_rect(),
        "Reset Library Filters",
        doc.collection != Collection::All
            || doc.status_filter.is_some()
            || doc.tag_filter.is_some()
            || !doc.search_query.is_empty(),
        false,
    );

    let stats_val = format!(
        "{} total | {} done | {} reading | {} unread | {} starred",
        doc.entries.len(),
        doc.status_count(ReadStatus::Done),
        doc.status_count(ReadStatus::Reading),
        doc.status_count(ReadStatus::Unread),
        doc.starred_count(),
    );
    tree.label_val(
        NID_LIBRARY_STATS,
        layout::library_stats_rect(),
        "Library Summary",
        &stats_val,
    );

    // 3. Center Paper List Pane
    tree.textbox(
        NID_SEARCH_INPUT,
        layout::search_input_rect(),
        "Search author, title, year, DOI, tag",
        &doc.search_query,
        doc.focus == FocusField::Search,
    );
    tree.button(
        NID_CLEAR_SEARCH,
        layout::clear_search_rect(),
        "Clear Search",
        !doc.search_query.is_empty(),
        false,
    );
    for (i, order) in SortOrder::ALL.iter().copied().enumerate() {
        let lbl = format!("Sort: {}", order.label());
        tree.button(
            NID_SORT_BASE + i as u32,
            layout::sort_btn_rect(i),
            &lbl,
            true,
            doc.sort_order == order,
        );
    }
    tree.button(
        NID_SCROLL_UP,
        layout::scroll_up_rect(),
        "Scroll Paper List Up",
        doc.list_scroll > 0,
        false,
    );
    let can_down = doc.list_scroll + layout::VISIBLE_PAPER_ROWS < doc.filtered_indices.len();
    tree.button(
        NID_SCROLL_DOWN,
        layout::scroll_down_rect(),
        "Scroll Paper List Down",
        can_down,
        false,
    );

    let rows = doc.visible_rows_count();
    let list_val = if doc.filtered_indices.is_empty() {
        String::from("0 matching papers")
    } else {
        format!(
            "{} papers (rows {}-{})",
            doc.filtered_indices.len(),
            doc.list_scroll + 1,
            doc.list_scroll + rows
        )
    };
    tree.push(
        NID_PAPER_LIST,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        layout::paper_list_header_rect(),
        "References List",
        &list_val,
    );

    for row in 0..rows {
        if let Some(entry) = doc.visible_entry_at(row) {
            let lbl = format!("{} ({})", entry.display_title(), entry.year);
            let val = format!(
                "{} | {} | {} | @{}",
                entry.short_authors_display(),
                entry.display_venue(),
                entry.status.label(),
                entry.citekey
            );
            tree.list_item_in(
                NID_PAPER_ROW_BASE + row as u32,
                NID_PAPER_LIST,
                layout::paper_row_rect(row),
                &lbl,
                &val,
                doc.selected_id == Some(entry.id),
            );
        }
    }

    // 4. Right Scholarly Inspector Shared Header (7 interactive controls)
    tree.tab(
        NID_TAB_CITE,
        layout::tab_cite_rect(),
        "Cite & BibTeX",
        doc.inspector_tab == InspectorTab::Citation,
        false,
    );
    tree.tab(
        NID_TAB_EDIT,
        layout::tab_edit_rect(),
        "Edit Entry",
        doc.inspector_tab == InspectorTab::Edit,
        false,
    );
    tree.tab(
        NID_TAB_NOTES,
        layout::tab_notes_rect(),
        "Notes & RIS",
        doc.inspector_tab == InspectorTab::Notes,
        false,
    );

    let (starred, st_lbl, ty_lbl, col_lbl) = match doc.selected_entry() {
        Some(e) => (
            e.starred,
            format!("Reading Status: {}", e.status.label()),
            format!("Entry Type: {}", e.entry_type.short_label()),
            format!("Assign Collection: {}", e.collection.short_label()),
        ),
        None => (
            false,
            String::from("Reading Status"),
            String::from("Entry Type"),
            String::from("Assign Collection"),
        ),
    };
    tree.checkbox(
        NID_TOGGLE_STAR,
        layout::toggle_star_rect(),
        "Star Paper (S)",
        starred,
        has_sel,
    );
    tree.button(
        NID_CYCLE_STATUS,
        layout::cycle_status_rect(),
        &st_lbl,
        has_sel,
        false,
    );
    tree.button(
        NID_CYCLE_TYPE,
        layout::cycle_type_rect(),
        &ty_lbl,
        has_sel,
        false,
    );
    tree.button(
        NID_CYCLE_COL,
        layout::cycle_col_rect(),
        &col_lbl,
        has_sel,
        false,
    );

    // 5. Right Inspector Tab Body
    match doc.inspector_tab {
        InspectorTab::Citation => {
            let meta_val = match doc.selected_entry() {
                Some(e) => format!(
                    "@{} | {} | DOI: {}",
                    e.citekey,
                    e.display_title(),
                    if e.doi.is_empty() { "none" } else { &e.doi }
                ),
                None => String::from("No reference selected"),
            };
            tree.label_val(
                NID_SELECTED_META,
                layout::selected_meta_rect(),
                "Selected Reference",
                &meta_val,
            );
            for (i, st) in CitationStyle::ALL.iter().copied().enumerate() {
                let lbl = format!("Style: {}", st.full_label());
                tree.button(
                    NID_STYLE_BASE + i as u32,
                    layout::style_btn_rect(i),
                    &lbl,
                    true,
                    doc.citation_style == st,
                );
            }
            let cite_val = doc.selected_citation_text();
            tree.label_val(
                NID_CITATION_PREVIEW,
                layout::citation_preview_rect(),
                &format!("Formatted Citation ({})", doc.citation_style.full_label()),
                &cite_val,
            );
            tree.button(
                NID_SOURCE_BIB,
                layout::source_bib_rect(),
                "Source View: BibTeX (.bib)",
                true,
                doc.source_format == SourceFormat::BibTex,
            );
            tree.button(
                NID_SOURCE_RIS,
                layout::source_ris_rect(),
                "Source View: RIS (.ris)",
                true,
                doc.source_format == SourceFormat::Ris,
            );
            let src_val = doc.selected_source_text();
            let src_lbl = match doc.source_format {
                SourceFormat::BibTex => "BibTeX Source Inspector",
                SourceFormat::Ris => "RIS Source Inspector",
            };
            tree.label_val(
                NID_SOURCE_PREVIEW,
                layout::source_preview_rect(),
                src_lbl,
                &src_val,
            );
        }
        InspectorTab::Edit => {
            let (ck, ti, au, ve, yr, vol, pg, doi, url, tags, abs) = match doc.selected_entry() {
                Some(e) => (
                    e.citekey.as_str(),
                    e.title.as_str(),
                    e.authors.as_str(),
                    e.venue.as_str(),
                    if e.year > 0 {
                        format!("{}", e.year)
                    } else {
                        String::new()
                    },
                    e.volume.as_str(),
                    e.pages.as_str(),
                    e.doi.as_str(),
                    e.url.as_str(),
                    e.tags_csv(),
                    e.abstract_text.as_str(),
                ),
                None => ("", "", "", "", String::new(), "", "", "", "", String::new(), ""),
            };
            tree.textbox(
                NID_EDIT_CITEKEY,
                layout::edit_citekey_rect(),
                "Edit Citekey",
                ck,
                doc.focus == FocusField::EditCitekey,
            );
            tree.textbox(
                NID_EDIT_TITLE,
                layout::edit_title_rect(),
                "Edit Title",
                ti,
                doc.focus == FocusField::EditTitle,
            );
            tree.textbox(
                NID_EDIT_AUTHORS,
                layout::edit_authors_rect(),
                "Edit Authors (and-separated)",
                au,
                doc.focus == FocusField::EditAuthors,
            );
            tree.textbox(
                NID_EDIT_VENUE,
                layout::edit_venue_rect(),
                "Edit Journal / Booktitle",
                ve,
                doc.focus == FocusField::EditVenue,
            );
            {
                let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_ADJUST;
                if doc.focus == FocusField::EditYear {
                    st |= ST_FOCUSED;
                }
                tree.push(
                    NID_EDIT_YEAR,
                    Role::Textbox,
                    st,
                    layout::edit_year_rect(),
                    "Edit Year",
                    &yr,
                );
            }
            tree.textbox(
                NID_EDIT_VOLUME,
                layout::edit_volume_rect(),
                "Edit Volume",
                vol,
                doc.focus == FocusField::EditVolume,
            );
            tree.textbox(
                NID_EDIT_PAGES,
                layout::edit_pages_rect(),
                "Edit Pages",
                pg,
                doc.focus == FocusField::EditPages,
            );
            tree.textbox(
                NID_EDIT_DOI,
                layout::edit_doi_rect(),
                "Edit DOI",
                doi,
                doc.focus == FocusField::EditDoi,
            );
            tree.textbox(
                NID_EDIT_URL,
                layout::edit_url_rect(),
                "Edit URL",
                url,
                doc.focus == FocusField::EditUrl,
            );
            tree.textbox(
                NID_EDIT_TAGS,
                layout::edit_tags_rect(),
                "Edit Tags (comma-separated)",
                &tags,
                doc.focus == FocusField::EditTags,
            );
            tree.textbox(
                NID_EDIT_ABSTRACT,
                layout::edit_abstract_rect(),
                "Edit Abstract",
                abs,
                doc.focus == FocusField::EditAbstract,
            );
            tree.button(
                NID_AUTO_CITEKEY,
                layout::auto_citekey_rect(),
                "Auto-Generate Citekey",
                has_sel,
                false,
            );
            tree.button(
                NID_COPY_BIB,
                layout::copy_bib_rect(),
                "Copy Entry BibTeX",
                has_sel,
                false,
            );
        }
        InspectorTab::Notes => {
            let (abs, notes) = match doc.selected_entry() {
                Some(e) => (e.abstract_text.as_str(), e.notes.as_str()),
                None => ("No reference selected.", ""),
            };
            tree.label_val(
                NID_ABSTRACT_BOX,
                layout::abstract_box_rect(),
                "Paper Abstract",
                abs,
            );
            tree.textbox(
                NID_EDIT_NOTES,
                layout::edit_notes_rect(),
                "Reading Notes",
                notes,
                doc.focus == FocusField::EditNotes,
            );
            tree.button(
                NID_CLEAR_NOTES,
                layout::clear_notes_rect(),
                "Clear Reading Notes",
                has_sel,
                false,
            );
            tree.button(
                NID_COPY_RIS,
                layout::copy_ris_rect(),
                "Copy Entry RIS",
                has_sel,
                false,
            );
            tree.button(
                NID_COPY_BIB_NOTES,
                layout::copy_bib_notes_rect(),
                "Copy Entry BibTeX",
                has_sel,
                false,
            );
            let ris_val = doc.selected_ris_text();
            tree.label_val(
                NID_RIS_PREVIEW,
                layout::ris_preview_rect(),
                "RIS Record Preview",
                &ris_val,
            );
        }
    }

    // 6. Status Bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn handle_list_scroll(doc: &mut CiteDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = doc.filtered_indices.len().saturating_sub(layout::VISIBLE_PAPER_ROWS);
    if verb_eq(s, "up") {
        doc.scroll_list(-1);
    } else if verb_eq(s, "down") {
        doc.scroll_list(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.scroll_list(-(layout::VISIBLE_PAPER_ROWS as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.scroll_list(layout::VISIBLE_PAPER_ROWS as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.list_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.list_scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, doc.list_scroll as i32, 1, 0, max_scroll as i32) {
        doc.list_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("List scroll {}/{}", doc.list_scroll, max_scroll);
    SemanticOutcome::Ok
}

fn handle_list_adjust(doc: &mut CiteDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() || doc.filtered_indices.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let cur = doc
        .selected_id
        .and_then(|sid| {
            doc.filtered_indices
                .iter()
                .position(|&idx| doc.entries[idx].id == sid)
        })
        .unwrap_or(0) as i32;
    let max_idx = (doc.filtered_indices.len() - 1) as i32;
    let Some(next) = parse_adjust_delta(s, cur, 1, 0, max_idx) else {
        return SemanticOutcome::Unsupported;
    };
    let next_id = doc.entries[doc.filtered_indices[next as usize]].id;
    doc.selected_id = Some(next_id);
    doc.ensure_selected_visible();
    if let Some(e) = doc.selected_entry() {
        doc.status = format!("Selected @{}", e.citekey);
    }
    SemanticOutcome::Ok
}

fn handle_year_adjust(doc: &mut CiteDocument, raw: &str) -> SemanticOutcome {
    let Some(cur) = doc.selected_entry().map(|e| e.year as i32) else {
        return SemanticOutcome::NotFound;
    };
    let base = if cur == 0 { 2025 } else { cur };
    let Some(next) = parse_adjust_delta(raw.trim(), base, 1, 1900, 2100) else {
        return SemanticOutcome::Unsupported;
    };
    let s = format!("{next}");
    if doc.update_selected_field(FocusField::EditYear, &s) {
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::NotFound
    }
}

fn parse_collection_arg(arg: &str) -> Option<Collection> {
    let s = arg.trim();
    if verb_eq(s, "all") {
        Some(Collection::All)
    } else if verb_eq(s, "ai") || verb_eq(s, "ai_llms") || verb_eq(s, "llms") || verb_eq(s, "ml") {
        Some(Collection::AiLlms)
    } else if verb_eq(s, "os") || verb_eq(s, "systems") || verb_eq(s, "os_systems") {
        Some(Collection::OsSystems)
    } else if verb_eq(s, "security") || verb_eq(s, "sec") {
        Some(Collection::Security)
    } else if verb_eq(s, "starred") || verb_eq(s, "star") {
        Some(Collection::Starred)
    } else {
        None
    }
}

fn parse_style_arg(arg: &str) -> Option<CitationStyle> {
    let s = arg.trim();
    if let Ok(idx) = s.parse::<usize>() {
        return (idx < CitationStyle::ALL.len()).then(|| CitationStyle::from_index(idx));
    }
    if verb_eq(s, "apa") || verb_eq(s, "apa7") {
        Some(CitationStyle::Apa7)
    } else if verb_eq(s, "ieee") {
        Some(CitationStyle::Ieee)
    } else if verb_eq(s, "mla") || verb_eq(s, "mla9") {
        Some(CitationStyle::Mla9)
    } else if verb_eq(s, "chicago") {
        Some(CitationStyle::Chicago)
    } else if verb_eq(s, "nature") {
        Some(CitationStyle::Nature)
    } else {
        None
    }
}

fn parse_field_name(name: &str) -> Option<FocusField> {
    if verb_eq(name, "citekey") || verb_eq(name, "key") {
        Some(FocusField::EditCitekey)
    } else if verb_eq(name, "title") {
        Some(FocusField::EditTitle)
    } else if verb_eq(name, "authors") || verb_eq(name, "author") {
        Some(FocusField::EditAuthors)
    } else if verb_eq(name, "venue") || verb_eq(name, "journal") || verb_eq(name, "booktitle") {
        Some(FocusField::EditVenue)
    } else if verb_eq(name, "year") {
        Some(FocusField::EditYear)
    } else if verb_eq(name, "volume") || verb_eq(name, "vol") {
        Some(FocusField::EditVolume)
    } else if verb_eq(name, "pages") {
        Some(FocusField::EditPages)
    } else if verb_eq(name, "doi") {
        Some(FocusField::EditDoi)
    } else if verb_eq(name, "url") {
        Some(FocusField::EditUrl)
    } else if verb_eq(name, "tags") || verb_eq(name, "keywords") {
        Some(FocusField::EditTags)
    } else if verb_eq(name, "abstract") {
        Some(FocusField::EditAbstract)
    } else if verb_eq(name, "notes") || verb_eq(name, "note") {
        Some(FocusField::EditNotes)
    } else {
        None
    }
}

/// Execute a Semantic Control v3 command string against CiteVault state.
pub fn execute_command<F: FsBackend>(
    doc: &mut CiteDocument,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "search") {
        let q = unquote_if_wrapped(args);
        doc.set_search_query(q);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "search", q, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "collection") || verb_eq(verb, "col") {
        let Some(col) = parse_collection_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_collection(col);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "collection", col.label(), &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter.status") {
        let a = args.trim();
        let filt = if verb_eq(a, "all") || verb_eq(a, "clear") {
            None
        } else if verb_eq(a, "unread") {
            Some(ReadStatus::Unread)
        } else if verb_eq(a, "reading") {
            Some(ReadStatus::Reading)
        } else if verb_eq(a, "done") || verb_eq(a, "read") {
            Some(ReadStatus::Done)
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_status_filter(filt);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "filter.status", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter.tag") || verb_eq(verb, "tag") {
        let a = unquote_if_wrapped(args).trim_start_matches('#');
        if a.is_empty() || verb_eq(a, "clear") || verb_eq(a, "none") {
            doc.tag_filter = None;
            doc.list_scroll = 0;
            doc.recompute();
            doc.ensure_selected_visible();
            doc.status = String::from("Cleared tag filter");
        } else {
            doc.tag_filter = Some(String::from(a));
            doc.list_scroll = 0;
            doc.recompute();
            doc.ensure_selected_visible();
            doc.status = format!("Filtered by tag #{a} ({} papers)", doc.filtered_indices.len());
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "filter.tag", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter.clear") {
        doc.clear_all_filters();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "filter.clear", "library", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sort") {
        let a = args.trim();
        let ord = if verb_eq(a, "year") || verb_eq(a, "year_desc") {
            SortOrder::YearDesc
        } else if verb_eq(a, "author") || verb_eq(a, "author_asc") {
            SortOrder::AuthorAsc
        } else if verb_eq(a, "title") || verb_eq(a, "title_asc") {
            SortOrder::TitleAsc
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_sort_order(ord);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "sort", ord.label(), &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        let out = handle_list_scroll(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "scroll", args.trim(), &doc.status);
        }
        return out;
    }

    if verb_eq(verb, "select") {
        let a = args.trim();
        if verb_eq(a, "next") {
            doc.move_selection(1);
        } else if verb_eq(a, "prev") {
            doc.move_selection(-1);
        } else if let Some(row_str) = parse_kv_arg(a, "row") {
            let Ok(row) = row_str.parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            if !doc.select_visible_row(row) {
                return SemanticOutcome::Unsupported;
            }
        } else {
            let clean = a.trim_start_matches('@').trim_start_matches('#');
            if let Ok(id) = clean.parse::<u32>() {
                if doc.entries.iter().any(|e| e.id == id) {
                    doc.selected_id = Some(id);
                    doc.ensure_selected_visible();
                    if let Some(e) = doc.selected_entry() {
                        doc.status = format!("Selected @{}", e.citekey);
                    }
                } else {
                    return SemanticOutcome::Unsupported;
                }
            } else if let Some(e) = doc
                .entries
                .iter()
                .find(|e| e.citekey.eq_ignore_ascii_case(clean))
            {
                let id = e.id;
                let key = e.citekey.clone();
                doc.selected_id = Some(id);
                doc.ensure_selected_visible();
                doc.status = format!("Selected @{key}");
            } else {
                return SemanticOutcome::Unsupported;
            }
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "select", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        if verb_eq(a, "cite") || verb_eq(a, "citation") || verb_eq(a, "bibtex") {
            doc.inspector_tab = InspectorTab::Citation;
            doc.focus = FocusField::None;
            doc.status = String::from("Inspector: Citation Preview & BibTeX Source");
        } else if verb_eq(a, "edit") {
            doc.inspector_tab = InspectorTab::Edit;
            doc.focus = FocusField::None;
            doc.status = String::from("Inspector: Edit Entry Fields");
        } else if verb_eq(a, "notes") || verb_eq(a, "ris") {
            doc.inspector_tab = InspectorTab::Notes;
            doc.focus = FocusField::None;
            doc.status = String::from("Inspector: Reading Notes & RIS");
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "tab", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "style") {
        let Some(st) = parse_style_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_citation_style(st);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "style", st.full_label(), &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "source") {
        let a = args.trim();
        if verb_eq(a, "bib") || verb_eq(a, "bibtex") {
            doc.source_format = SourceFormat::BibTex;
            doc.status = String::from("Source inspector: BibTeX (.bib)");
        } else if verb_eq(a, "ris") {
            doc.source_format = SourceFormat::Ris;
            doc.status = String::from("Source inspector: RIS (.ris)");
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "source", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "add") {
        doc.add_new_entry();
        if let Some(t) = parse_kv_arg(args, "title") {
            doc.update_selected_field(FocusField::EditTitle, t);
        }
        if let Some(a) = parse_kv_arg(args, "authors").or_else(|| parse_kv_arg(args, "author")) {
            doc.update_selected_field(FocusField::EditAuthors, a);
        }
        if let Some(v) = parse_kv_arg(args, "venue").or_else(|| parse_kv_arg(args, "journal")) {
            doc.update_selected_field(FocusField::EditVenue, v);
        }
        if let Some(y) = parse_kv_arg(args, "year") {
            doc.update_selected_field(FocusField::EditYear, y);
        }
        if let Some(d) = parse_kv_arg(args, "doi") {
            doc.update_selected_field(FocusField::EditDoi, d);
        }
        if let Some(tg) = parse_kv_arg(args, "tags") {
            doc.update_selected_field(FocusField::EditTags, tg);
        }
        if let Some(ty) = parse_kv_arg(args, "type") {
            if let Some(e) = doc.selected_entry_mut() {
                e.entry_type = EntryType::from_bib_type(ty);
            }
        }
        if let Some(ck) = parse_kv_arg(args, "citekey").or_else(|| parse_kv_arg(args, "key")) {
            doc.update_selected_field(FocusField::EditCitekey, ck);
        } else if parse_kv_arg(args, "title").is_some() || parse_kv_arg(args, "authors").is_some() {
            doc.auto_citekey_selected();
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "add", "entry", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "duplicate") || verb_eq(verb, "dup") {
        if !doc.duplicate_selected() {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "duplicate", "entry", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "delete") || verb_eq(verb, "del") {
        if !doc.delete_selected() {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "delete", "entry", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "edit") {
        let (field_tok, val_raw) = parse_command_line(args);
        let Some(field) = parse_field_name(field_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let val = unquote_if_wrapped(val_raw);
        if !doc.update_selected_field(field, val) {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "edit", field_tok, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "star") {
        if doc.selected_entry().is_none() {
            return SemanticOutcome::Unsupported;
        }
        let a = args.trim();
        let cur = doc.selected_entry().unwrap().starred;
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_star_selected();
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            if !cur {
                doc.toggle_star_selected();
            }
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            if cur {
                doc.toggle_star_selected();
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "star", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status.set") {
        if doc.selected_entry().is_none() {
            return SemanticOutcome::Unsupported;
        }
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            doc.cycle_status_selected();
        } else {
            let target = if verb_eq(a, "unread") {
                ReadStatus::Unread
            } else if verb_eq(a, "reading") {
                ReadStatus::Reading
            } else if verb_eq(a, "done") || verb_eq(a, "read") {
                ReadStatus::Done
            } else {
                return SemanticOutcome::Unsupported;
            };
            while doc.selected_entry().is_some_and(|e| e.status != target) {
                doc.cycle_status_selected();
            }
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "status.set", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "type.set") {
        if doc.selected_entry().is_none() {
            return SemanticOutcome::Unsupported;
        }
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            doc.cycle_type_selected();
        } else {
            let target = if verb_eq(a, "article") {
                EntryType::Article
            } else if verb_eq(a, "inproceedings") || verb_eq(a, "inproc") || verb_eq(a, "conf") {
                EntryType::InProceedings
            } else if verb_eq(a, "book") {
                EntryType::Book
            } else if verb_eq(a, "misc") {
                EntryType::Misc
            } else {
                return SemanticOutcome::Unsupported;
            };
            while doc.selected_entry().is_some_and(|e| e.entry_type != target) {
                doc.cycle_type_selected();
            }
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "type.set", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "assign") {
        if doc.selected_entry().is_none() {
            return SemanticOutcome::Unsupported;
        }
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            doc.cycle_collection_selected();
        } else {
            let target = match parse_collection_arg(a) {
                Some(Collection::AiLlms) => Collection::AiLlms,
                Some(Collection::OsSystems) => Collection::OsSystems,
                Some(Collection::Security) => Collection::Security,
                _ => return SemanticOutcome::Unsupported,
            };
            while doc.selected_entry().is_some_and(|e| e.collection != target) {
                doc.cycle_collection_selected();
            }
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "assign", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "citekey.auto") {
        if !doc.auto_citekey_selected() {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "citekey.auto", "entry", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "notes.clear") {
        if !doc.clear_notes_selected() {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "notes.clear", "entry", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "copy") {
        let a = args.trim();
        let ok = if a.is_empty() || verb_eq(a, "cite") || verb_eq(a, "citation") {
            doc.copy_formatted_citation().is_some()
        } else if verb_eq(a, "latex") || verb_eq(a, "tex") {
            doc.copy_latex_cite().is_some()
        } else if verb_eq(a, "bib") || verb_eq(a, "bibtex") {
            doc.copy_bibtex_entry().is_some()
        } else if verb_eq(a, "ris") {
            doc.copy_ris_entry().is_some()
        } else {
            return SemanticOutcome::Unsupported;
        };
        if !ok {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "copy", a, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "undo", "library", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "redo", "library", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path set to {}", doc.file_path);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "path", p, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "import") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.import_from_fs(fs) {
            doc.status = format!("Import failed: {e}");
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "import", &doc.file_path, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "import.bib") {
        if args.trim().is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let n = doc.import_inline_bibtex(args);
        if n == 0 {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "import.bib", "inline", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let fmt = args.trim();
        let res = if verb_eq(fmt, "bib") || verb_eq(fmt, "bibtex") {
            doc.export_bibtex_to_fs(fs).map(|_| ())
        } else if verb_eq(fmt, "ris") {
            doc.export_ris_to_fs(fs).map(|_| ())
        } else if verb_eq(fmt, "md") || verb_eq(fmt, "markdown") {
            doc.export_markdown_to_fs(fs).map(|_| ())
        } else if verb_eq(fmt, "pdf") {
            doc.export_pdf_to_fs(fs).map(|_| ())
        } else {
            return SemanticOutcome::Unsupported;
        };
        if let Err(e) = res {
            doc.status = format!("Export failed: {e}");
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "export", fmt, &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "reload") {
        doc.reload_showcase();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "reload", "showcase", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: search collection filter.* sort scroll select tab style source add edit star copy undo redo import export reload",
        );
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "help", "citevault", "listed commands");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "schema", "citevault", &doc.status);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let sel = doc
            .selected_entry()
            .map(|e| e.citekey.as_str())
            .unwrap_or("none");
        doc.status = format!(
            "{}/{} refs | col:{} | style:{} | sel:@{} | starred:{}",
            doc.filtered_indices.len(),
            doc.entries.len(),
            doc.collection.short_label(),
            doc.citation_style.short_label(),
            sel,
            doc.starred_count()
        );
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "status", "citevault", &doc.status);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Handle an incoming OS-Native Semantic Action (`Invoke`, `SetValue`, `Toggle`,
/// `Select`, `Focus`, `Scroll`, `Adjust`, `Command`), mutating visible app state.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut CiteDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 0. Root App Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        NID_PATH_INPUT => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.focus = FocusField::FilePath;
                doc.status = format!("Path set to {}", doc.file_path);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_IMPORT_FILE => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.import_from_fs(fs) {
                    doc.status = format!("Import failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_BIB => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_bibtex_to_fs(fs) {
                    doc.status = format!("BibTeX export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_RIS => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_ris_to_fs(fs) {
                    doc.status = format!("RIS export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_MD => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_markdown_to_fs(fs) {
                    doc.status = format!("Markdown export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PDF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_pdf_to_fs(fs) {
                    doc.status = format!("PDF export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ADD_ENTRY => match action {
            SemanticAction::Invoke => {
                doc.add_new_entry();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DUP_ENTRY => match action {
            SemanticAction::Invoke => {
                doc.duplicate_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEL_ENTRY => match action {
            SemanticAction::Invoke => {
                doc.delete_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                doc.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                doc.redo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_COPY_CITE => match action {
            SemanticAction::Invoke => {
                doc.copy_formatted_citation();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_COPY_LATEX => match action {
            SemanticAction::Invoke => {
                doc.copy_latex_cite();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RELOAD_DEMO => match action {
            SemanticAction::Invoke => {
                doc.reload_showcase();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Sidebar Collections
        n if (NID_COL_BASE..NID_COL_BASE + 5).contains(&n) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (n - NID_COL_BASE) as usize;
                doc.set_collection(Collection::SIDEBAR[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        // Status Filter
        n if (NID_STATUS_FILTER_BASE..NID_STATUS_FILTER_BASE + 4).contains(&n) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (n - NID_STATUS_FILTER_BASE) as usize;
                let filt = match idx {
                    1 => Some(ReadStatus::Unread),
                    2 => Some(ReadStatus::Reading),
                    3 => Some(ReadStatus::Done),
                    _ => None,
                };
                doc.set_status_filter(filt);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        // Popular Tag Filters
        n if (NID_TAG_SLOT_BASE..NID_TAG_SLOT_BASE + POPULAR_TAG_SLOTS as u32).contains(&n) => {
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke | SemanticAction::Select => {
                    let idx = (n - NID_TAG_SLOT_BASE) as usize;
                    if doc.toggle_tag_slot(idx) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_CLEAR_FILTERS => match action {
            SemanticAction::Invoke => {
                doc.clear_all_filters();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Search & Sort
        NID_SEARCH_INPUT => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(q) => {
                doc.set_search_query(q);
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR_SEARCH => match action {
            SemanticAction::Invoke => {
                doc.set_search_query("");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_SORT_BASE..NID_SORT_BASE + 3).contains(&n) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (n - NID_SORT_BASE) as usize;
                doc.set_sort_order(SortOrder::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                doc.scroll_list(-2);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_list_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCROLL_DOWN => match action {
            SemanticAction::Invoke => {
                doc.scroll_list(2);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_list_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_PAPER_LIST => match action {
            SemanticAction::Scroll(arg) => handle_list_scroll(doc, arg),
            SemanticAction::Adjust(arg) => handle_list_adjust(doc, arg),
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        n if (NID_PAPER_ROW_BASE..NID_PAPER_ROW_BASE + layout::VISIBLE_PAPER_ROWS as u32)
            .contains(&n) =>
        {
            if let SemanticAction::Scroll(arg) = action {
                return handle_list_scroll(doc, arg);
            }
            let row = (n - NID_PAPER_ROW_BASE) as usize;
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    if doc.select_visible_row(row) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Inspector Shared Header
        NID_TAB_CITE => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                doc.inspector_tab = InspectorTab::Citation;
                doc.focus = FocusField::None;
                doc.status = String::from("Inspector: Citation Preview & BibTeX Source");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_EDIT => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                doc.inspector_tab = InspectorTab::Edit;
                doc.focus = FocusField::None;
                doc.status = String::from("Inspector: Edit Entry Fields");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_NOTES => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                doc.inspector_tab = InspectorTab::Notes;
                doc.focus = FocusField::None;
                doc.status = String::from("Inspector: Reading Notes & RIS");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_STAR => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_star_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CYCLE_STATUS => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.cycle_status_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CYCLE_TYPE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.cycle_type_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CYCLE_COL => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.cycle_collection_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Citation Tab
        n if (NID_STYLE_BASE..NID_STYLE_BASE + 5).contains(&n) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (n - NID_STYLE_BASE) as usize;
                doc.set_citation_style(CitationStyle::from_index(idx));
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let cur = CitationStyle::ALL
                    .iter()
                    .position(|&s| s == doc.citation_style)
                    .unwrap_or(0) as i32;
                let Some(next) = parse_adjust_delta(arg, cur, 1, 0, 4) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_citation_style(CitationStyle::from_index(next as usize));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SOURCE_BIB => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.source_format = SourceFormat::BibTex;
                doc.status = String::from("Source inspector: BibTeX (.bib)");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SOURCE_RIS => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.source_format = SourceFormat::Ris;
                doc.status = String::from("Source inspector: RIS (.ris)");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Edit Tab Fields
        NID_EDIT_CITEKEY => handle_edit_field_act(doc, FocusField::EditCitekey, action),
        NID_EDIT_TITLE => handle_edit_field_act(doc, FocusField::EditTitle, action),
        NID_EDIT_AUTHORS => handle_edit_field_act(doc, FocusField::EditAuthors, action),
        NID_EDIT_VENUE => handle_edit_field_act(doc, FocusField::EditVenue, action),
        NID_EDIT_YEAR => match action {
            SemanticAction::Adjust(arg) => handle_year_adjust(doc, arg),
            other => handle_edit_field_act(doc, FocusField::EditYear, other),
        },
        NID_EDIT_VOLUME => handle_edit_field_act(doc, FocusField::EditVolume, action),
        NID_EDIT_PAGES => handle_edit_field_act(doc, FocusField::EditPages, action),
        NID_EDIT_DOI => handle_edit_field_act(doc, FocusField::EditDoi, action),
        NID_EDIT_URL => handle_edit_field_act(doc, FocusField::EditUrl, action),
        NID_EDIT_TAGS => handle_edit_field_act(doc, FocusField::EditTags, action),
        NID_EDIT_ABSTRACT => handle_edit_field_act(doc, FocusField::EditAbstract, action),
        NID_AUTO_CITEKEY => match action {
            SemanticAction::Invoke => {
                doc.auto_citekey_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_COPY_BIB | NID_COPY_BIB_NOTES => match action {
            SemanticAction::Invoke => {
                doc.copy_bibtex_entry();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Notes Tab
        NID_EDIT_NOTES => handle_edit_field_act(doc, FocusField::EditNotes, action),
        NID_CLEAR_NOTES => match action {
            SemanticAction::Invoke => {
                doc.clear_notes_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_COPY_RIS => match action {
            SemanticAction::Invoke => {
                doc.copy_ris_entry();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Non-interactive readouts
        NID_LIBRARY_STATS | NID_SELECTED_META | NID_CITATION_PREVIEW | NID_SOURCE_PREVIEW
        | NID_ABSTRACT_BOX | NID_RIS_PREVIEW | NID_STATUS => SemanticOutcome::Unsupported,

        _ => SemanticOutcome::NotFound,
    }
}

fn handle_edit_field_act(
    doc: &mut CiteDocument,
    field: FocusField,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match action {
        SemanticAction::Focus => {
            doc.focus = field;
            SemanticOutcome::Ok
        }
        SemanticAction::SetValue(v) => {
            if doc.update_selected_field(field, v) {
                doc.focus = field;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ => SemanticOutcome::Unsupported,
    }
}
