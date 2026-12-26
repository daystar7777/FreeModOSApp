//! CiteVault — OS-Native Semantic UI tree builder (`<= 96` nodes, `35-80` interactive
//! controls, strictly in-bounds & pairwise non-overlapping `Rect`s) and `OP_SEMANTIC_ACT` router.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::CiteDocument;
use crate::layout::{self, POPULAR_TAG_SLOTS, STATUS_RECT};
use crate::model::{
    CitationStyle, Collection, FocusField, InspectorTab, ReadStatus, SortOrder, SourceFormat,
};

// Stable unique non-zero semantic node IDs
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

/// Build the deterministic, bounded (`<= 96` nodes, strictly in-bounds and
/// pairwise non-overlapping) OS-Native Semantic Tree for CiteVault.
pub fn build_semantic_tree(doc: &CiteDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected_entry().is_some();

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
            tree.list_item(
                NID_PAPER_ROW_BASE + row as u32,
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
                    if e.year > 0 { format!("{}", e.year) } else { String::new() },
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
            tree.textbox(
                NID_EDIT_YEAR,
                layout::edit_year_rect(),
                "Edit Year",
                &yr,
                doc.focus == FocusField::EditYear,
            );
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

/// Handle an incoming OS-Native Semantic Action (`OP_SEMANTIC_ACT`), mutating
/// visible app state and returning `SemanticOutcome::Ok` on success.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut CiteDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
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
        NID_IMPORT_FILE => {
            if let Err(e) = doc.import_from_fs(fs) {
                doc.status = format!("Import failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_BIB => {
            if let Err(e) = doc.export_bibtex_to_fs(fs) {
                doc.status = format!("BibTeX export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_RIS => {
            if let Err(e) = doc.export_ris_to_fs(fs) {
                doc.status = format!("RIS export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_MD => {
            if let Err(e) = doc.export_markdown_to_fs(fs) {
                doc.status = format!("Markdown export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_ADD_ENTRY => {
            doc.add_new_entry();
            SemanticOutcome::Ok
        }
        NID_DUP_ENTRY => {
            doc.duplicate_selected();
            SemanticOutcome::Ok
        }
        NID_DEL_ENTRY => {
            doc.delete_selected();
            SemanticOutcome::Ok
        }
        NID_UNDO => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_COPY_CITE => {
            doc.copy_formatted_citation();
            SemanticOutcome::Ok
        }
        NID_COPY_LATEX => {
            doc.copy_latex_cite();
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }

        // Sidebar Collections
        n if (NID_COL_BASE..NID_COL_BASE + 5).contains(&n) => {
            let idx = (n - NID_COL_BASE) as usize;
            doc.set_collection(Collection::SIDEBAR[idx]);
            SemanticOutcome::Ok
        }
        // Status Filter
        n if (NID_STATUS_FILTER_BASE..NID_STATUS_FILTER_BASE + 4).contains(&n) => {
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
        // Popular Tag Filters
        n if (NID_TAG_SLOT_BASE..NID_TAG_SLOT_BASE + POPULAR_TAG_SLOTS as u32).contains(&n) => {
            let idx = (n - NID_TAG_SLOT_BASE) as usize;
            if doc.toggle_tag_slot(idx) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CLEAR_FILTERS => {
            doc.clear_all_filters();
            SemanticOutcome::Ok
        }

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
        NID_CLEAR_SEARCH => {
            doc.set_search_query("");
            SemanticOutcome::Ok
        }
        n if (NID_SORT_BASE..NID_SORT_BASE + 3).contains(&n) => {
            let idx = (n - NID_SORT_BASE) as usize;
            doc.set_sort_order(SortOrder::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_SCROLL_UP => {
            doc.scroll_list(-2);
            SemanticOutcome::Ok
        }
        NID_SCROLL_DOWN => {
            doc.scroll_list(2);
            SemanticOutcome::Ok
        }
        n if (NID_PAPER_ROW_BASE..NID_PAPER_ROW_BASE + layout::VISIBLE_PAPER_ROWS as u32)
            .contains(&n) =>
        {
            let row = (n - NID_PAPER_ROW_BASE) as usize;
            if doc.select_visible_row(row) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }

        // Inspector Shared Header
        NID_TAB_CITE => {
            doc.inspector_tab = InspectorTab::Citation;
            doc.focus = FocusField::None;
            doc.status = String::from("Inspector: Citation Preview & BibTeX Source");
            SemanticOutcome::Ok
        }
        NID_TAB_EDIT => {
            doc.inspector_tab = InspectorTab::Edit;
            doc.focus = FocusField::None;
            doc.status = String::from("Inspector: Edit Entry Fields");
            SemanticOutcome::Ok
        }
        NID_TAB_NOTES => {
            doc.inspector_tab = InspectorTab::Notes;
            doc.focus = FocusField::None;
            doc.status = String::from("Inspector: Reading Notes & RIS");
            SemanticOutcome::Ok
        }
        NID_TOGGLE_STAR => {
            doc.toggle_star_selected();
            SemanticOutcome::Ok
        }
        NID_CYCLE_STATUS => {
            doc.cycle_status_selected();
            SemanticOutcome::Ok
        }
        NID_CYCLE_TYPE => {
            doc.cycle_type_selected();
            SemanticOutcome::Ok
        }
        NID_CYCLE_COL => {
            doc.cycle_collection_selected();
            SemanticOutcome::Ok
        }

        // Citation Tab
        n if (NID_STYLE_BASE..NID_STYLE_BASE + 5).contains(&n) => {
            let idx = (n - NID_STYLE_BASE) as usize;
            doc.set_citation_style(CitationStyle::from_index(idx));
            SemanticOutcome::Ok
        }
        NID_SOURCE_BIB => {
            doc.source_format = SourceFormat::BibTex;
            doc.status = String::from("Source inspector: BibTeX (.bib)");
            SemanticOutcome::Ok
        }
        NID_SOURCE_RIS => {
            doc.source_format = SourceFormat::Ris;
            doc.status = String::from("Source inspector: RIS (.ris)");
            SemanticOutcome::Ok
        }

        // Edit Tab Fields
        NID_EDIT_CITEKEY => handle_edit_field_act(doc, FocusField::EditCitekey, action),
        NID_EDIT_TITLE => handle_edit_field_act(doc, FocusField::EditTitle, action),
        NID_EDIT_AUTHORS => handle_edit_field_act(doc, FocusField::EditAuthors, action),
        NID_EDIT_VENUE => handle_edit_field_act(doc, FocusField::EditVenue, action),
        NID_EDIT_YEAR => handle_edit_field_act(doc, FocusField::EditYear, action),
        NID_EDIT_VOLUME => handle_edit_field_act(doc, FocusField::EditVolume, action),
        NID_EDIT_PAGES => handle_edit_field_act(doc, FocusField::EditPages, action),
        NID_EDIT_DOI => handle_edit_field_act(doc, FocusField::EditDoi, action),
        NID_EDIT_URL => handle_edit_field_act(doc, FocusField::EditUrl, action),
        NID_EDIT_TAGS => handle_edit_field_act(doc, FocusField::EditTags, action),
        NID_EDIT_ABSTRACT => handle_edit_field_act(doc, FocusField::EditAbstract, action),
        NID_AUTO_CITEKEY => {
            doc.auto_citekey_selected();
            SemanticOutcome::Ok
        }
        NID_COPY_BIB | NID_COPY_BIB_NOTES => {
            doc.copy_bibtex_entry();
            SemanticOutcome::Ok
        }

        // Notes Tab
        NID_EDIT_NOTES => handle_edit_field_act(doc, FocusField::EditNotes, action),
        NID_CLEAR_NOTES => {
            doc.clear_notes_selected();
            SemanticOutcome::Ok
        }
        NID_COPY_RIS => {
            doc.copy_ris_entry();
            SemanticOutcome::Ok
        }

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
