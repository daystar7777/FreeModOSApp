//! CiteVault — Deterministic pure-integer `880 x 580` at `(68, 46)` layout shared
//! by `ui.rs` (rendering + hit-testing) and `semantic.rs` (OS-native semantic UI).
//! Every semantic rectangle is strictly inside `0..880 x 32..580` and pairwise disjoint.

use gui_core::Rect;

use crate::model::InspectorTab;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const APP_CONTROL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H);
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const SIDEBAR_RECT: Rect = Rect::from_xywh(0, 68, 168, 486);
pub const LIST_PANE_RECT: Rect = Rect::from_xywh(168, 68, 380, 486);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(548, 68, WIN_W - 548, 486);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const VISIBLE_PAPER_ROWS: usize = 8;
pub const POPULAR_TAG_SLOTS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    PathInput,
    ImportFile,
    ExportBib,
    ExportRis,
    ExportMd,
    ExportPdf,
    AddEntry,
    DupEntry,
    DelEntry,
    Undo,
    Redo,
    CopyCite,
    CopyLatex,
    ReloadDemo,

    // Left Sidebar
    Collection(usize),   // 0..5
    StatusFilter(usize), // 0=All, 1=Unread, 2=Reading, 3=Done
    TagSlot(usize),      // 0..6
    ClearFilters,

    // Center Paper List
    SearchInput,
    ClearSearch,
    SortOrder(usize), // 0=YearDesc, 1=AuthorAsc, 2=TitleAsc
    ScrollUp,
    ScrollDown,
    PaperRow(usize), // 0..8

    // Right Inspector Shared Header
    TabCite,
    TabEdit,
    TabNotes,
    ToggleStar,
    CycleStatus,
    CycleType,
    CycleCollection,

    // Inspector Citation Tab
    CitationStyle(usize), // 0..5
    SourceBib,
    SourceRis,

    // Inspector Edit Tab
    EditCitekey,
    EditTitle,
    EditAuthors,
    EditVenue,
    EditYear,
    EditVolume,
    EditPages,
    EditDoi,
    EditUrl,
    EditTags,
    EditAbstract,
    AutoCitekey,
    CopyBib,

    // Inspector Notes Tab
    EditNotes,
    ClearNotes,
    CopyRis,
    CopyBibNotes,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`)
// ============================================================================

pub fn path_input_rect() -> Rect { Rect::from_xywh(8, 37, 152, 26) }
pub fn import_file_rect() -> Rect { Rect::from_xywh(164, 37, 56, 26) }
pub fn export_bib_rect() -> Rect { Rect::from_xywh(226, 37, 46, 26) }
pub fn export_ris_rect() -> Rect { Rect::from_xywh(276, 37, 46, 26) }
pub fn export_md_rect() -> Rect { Rect::from_xywh(326, 37, 44, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(374, 37, 44, 26) }

pub fn add_entry_rect() -> Rect { Rect::from_xywh(428, 37, 52, 26) }
pub fn dup_entry_rect() -> Rect { Rect::from_xywh(484, 37, 42, 26) }
pub fn del_entry_rect() -> Rect { Rect::from_xywh(530, 37, 40, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(580, 37, 48, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(632, 37, 48, 26) }

pub fn copy_cite_rect() -> Rect { Rect::from_xywh(690, 37, 74, 26) }
pub fn copy_latex_rect() -> Rect { Rect::from_xywh(768, 37, 56, 26) }
pub fn reload_demo_rect() -> Rect { Rect::from_xywh(828, 37, 44, 26) }

// ============================================================================
// Left Sidebar (`x = 0..168`, `y = 68..554`)
// ============================================================================

pub fn col_btn_rect(idx: usize) -> Rect {
    Rect::from_xywh(8, 96 + (idx as i32) * 30, 152, 26)
}

pub fn status_filter_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(8 + col * 78, 274 + row * 28, 74, 24)
}

pub fn tag_slot_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(8 + col * 78, 358 + row * 26, 74, 22)
}

pub fn clear_filters_rect() -> Rect { Rect::from_xywh(8, 440, 152, 24) }
pub fn library_stats_rect() -> Rect { Rect::from_xywh(8, 472, 152, 74) }

// ============================================================================
// Center Paper List Pane (`x = 168..548`, `y = 68..554`)
// ============================================================================

pub fn search_input_rect() -> Rect { Rect::from_xywh(176, 74, 314, 26) }
pub fn clear_search_rect() -> Rect { Rect::from_xywh(494, 74, 46, 26) }

pub fn sort_btn_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(212, 104, 78, 24),
        1 => Rect::from_xywh(294, 104, 82, 24),
        _ => Rect::from_xywh(380, 104, 72, 24),
    }
}

pub fn scroll_up_rect() -> Rect { Rect::from_xywh(486, 104, 25, 24) }
pub fn scroll_down_rect() -> Rect { Rect::from_xywh(515, 104, 25, 24) }

pub fn paper_list_header_rect() -> Rect { Rect::from_xywh(176, 130, 364, 9) }

pub fn paper_row_rect(row: usize) -> Rect {
    Rect::from_xywh(176, 140 + (row as i32) * 51, 364, 48)
}

// ============================================================================
// Right Scholarly Inspector (`x = 548..880`, `y = 68..554`)
// ============================================================================

pub fn tab_cite_rect() -> Rect { Rect::from_xywh(556, 74, 114, 26) }
pub fn tab_edit_rect() -> Rect { Rect::from_xywh(674, 74, 96, 26) }
pub fn tab_notes_rect() -> Rect { Rect::from_xywh(774, 74, 98, 26) }

pub fn toggle_star_rect() -> Rect { Rect::from_xywh(556, 104, 72, 24) }
pub fn cycle_status_rect() -> Rect { Rect::from_xywh(632, 104, 86, 24) }
pub fn cycle_type_rect() -> Rect { Rect::from_xywh(722, 104, 74, 24) }
pub fn cycle_col_rect() -> Rect { Rect::from_xywh(800, 104, 72, 24) }

// Citation & BibTeX Tab
pub fn selected_meta_rect() -> Rect { Rect::from_xywh(556, 136, 316, 62) }

pub fn style_btn_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(556, 204, 58, 24),
        1 => Rect::from_xywh(618, 204, 54, 24),
        2 => Rect::from_xywh(676, 204, 60, 24),
        3 => Rect::from_xywh(740, 204, 66, 24),
        _ => Rect::from_xywh(810, 204, 62, 24),
    }
}

pub fn citation_preview_rect() -> Rect { Rect::from_xywh(556, 234, 316, 114) }
pub fn source_bib_rect() -> Rect { Rect::from_xywh(714, 354, 78, 22) }
pub fn source_ris_rect() -> Rect { Rect::from_xywh(796, 354, 76, 22) }
pub fn source_preview_rect() -> Rect { Rect::from_xywh(556, 380, 316, 166) }

// Edit Entry Tab
pub fn edit_citekey_rect() -> Rect { Rect::from_xywh(624, 140, 248, 26) }
pub fn edit_title_rect() -> Rect { Rect::from_xywh(624, 174, 248, 26) }
pub fn edit_authors_rect() -> Rect { Rect::from_xywh(624, 208, 248, 26) }
pub fn edit_venue_rect() -> Rect { Rect::from_xywh(624, 242, 248, 26) }
pub fn edit_year_rect() -> Rect { Rect::from_xywh(624, 276, 94, 26) }
pub fn edit_volume_rect() -> Rect { Rect::from_xywh(748, 276, 124, 26) }
pub fn edit_pages_rect() -> Rect { Rect::from_xywh(624, 310, 248, 26) }
pub fn edit_doi_rect() -> Rect { Rect::from_xywh(624, 344, 248, 26) }
pub fn edit_url_rect() -> Rect { Rect::from_xywh(624, 378, 248, 26) }
pub fn edit_tags_rect() -> Rect { Rect::from_xywh(624, 412, 248, 26) }
pub fn edit_abstract_rect() -> Rect { Rect::from_xywh(556, 464, 316, 46) }
pub fn auto_citekey_rect() -> Rect { Rect::from_xywh(556, 518, 154, 26) }
pub fn copy_bib_rect() -> Rect { Rect::from_xywh(718, 518, 154, 26) }

// Notes & RIS Tab
pub fn abstract_box_rect() -> Rect { Rect::from_xywh(556, 138, 316, 108) }
pub fn edit_notes_rect() -> Rect { Rect::from_xywh(556, 270, 316, 114) }
pub fn clear_notes_rect() -> Rect { Rect::from_xywh(556, 390, 96, 24) }
pub fn copy_ris_rect() -> Rect { Rect::from_xywh(658, 390, 104, 24) }
pub fn copy_bib_notes_rect() -> Rect { Rect::from_xywh(768, 390, 104, 24) }
pub fn ris_preview_rect() -> Rect { Rect::from_xywh(556, 422, 316, 124) }

/// Unified deterministic hit-test shared between pointer input and hover rendering.
pub fn hit_ui(
    x: i32,
    y: i32,
    visible_rows: usize,
    tag_count: usize,
    tab: InspectorTab,
) -> Option<UiTarget> {
    // 1. Top Toolbar
    let toolbar_items = [
        (path_input_rect(), UiTarget::PathInput),
        (import_file_rect(), UiTarget::ImportFile),
        (export_bib_rect(), UiTarget::ExportBib),
        (export_ris_rect(), UiTarget::ExportRis),
        (export_md_rect(), UiTarget::ExportMd),
        (export_pdf_rect(), UiTarget::ExportPdf),
        (add_entry_rect(), UiTarget::AddEntry),
        (dup_entry_rect(), UiTarget::DupEntry),
        (del_entry_rect(), UiTarget::DelEntry),
        (undo_rect(), UiTarget::Undo),
        (redo_rect(), UiTarget::Redo),
        (copy_cite_rect(), UiTarget::CopyCite),
        (copy_latex_rect(), UiTarget::CopyLatex),
        (reload_demo_rect(), UiTarget::ReloadDemo),
    ];
    for (r, t) in toolbar_items {
        if r.contains_point(x, y) {
            return Some(t);
        }
    }

    // 2. Left Sidebar
    for i in 0..5 {
        if col_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::Collection(i));
        }
    }
    for i in 0..4 {
        if status_filter_rect(i).contains_point(x, y) {
            return Some(UiTarget::StatusFilter(i));
        }
    }
    let tags_n = tag_count.min(POPULAR_TAG_SLOTS);
    for i in 0..tags_n {
        if tag_slot_rect(i).contains_point(x, y) {
            return Some(UiTarget::TagSlot(i));
        }
    }
    if clear_filters_rect().contains_point(x, y) {
        return Some(UiTarget::ClearFilters);
    }

    // 3. Center Paper List
    if search_input_rect().contains_point(x, y) {
        return Some(UiTarget::SearchInput);
    }
    if clear_search_rect().contains_point(x, y) {
        return Some(UiTarget::ClearSearch);
    }
    for i in 0..3 {
        if sort_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::SortOrder(i));
        }
    }
    if scroll_up_rect().contains_point(x, y) {
        return Some(UiTarget::ScrollUp);
    }
    if scroll_down_rect().contains_point(x, y) {
        return Some(UiTarget::ScrollDown);
    }
    let rows_n = visible_rows.min(VISIBLE_PAPER_ROWS);
    for row in 0..rows_n {
        if paper_row_rect(row).contains_point(x, y) {
            return Some(UiTarget::PaperRow(row));
        }
    }

    // 4. Right Inspector Shared Header
    let shared_insp = [
        (tab_cite_rect(), UiTarget::TabCite),
        (tab_edit_rect(), UiTarget::TabEdit),
        (tab_notes_rect(), UiTarget::TabNotes),
        (toggle_star_rect(), UiTarget::ToggleStar),
        (cycle_status_rect(), UiTarget::CycleStatus),
        (cycle_type_rect(), UiTarget::CycleType),
        (cycle_col_rect(), UiTarget::CycleCollection),
    ];
    for (r, t) in shared_insp {
        if r.contains_point(x, y) {
            return Some(t);
        }
    }

    // 5. Tab-Specific Inspector Controls
    match tab {
        InspectorTab::Citation => {
            for i in 0..5 {
                if style_btn_rect(i).contains_point(x, y) {
                    return Some(UiTarget::CitationStyle(i));
                }
            }
            if source_bib_rect().contains_point(x, y) {
                return Some(UiTarget::SourceBib);
            }
            if source_ris_rect().contains_point(x, y) {
                return Some(UiTarget::SourceRis);
            }
        }
        InspectorTab::Edit => {
            let edit_items = [
                (edit_citekey_rect(), UiTarget::EditCitekey),
                (edit_title_rect(), UiTarget::EditTitle),
                (edit_authors_rect(), UiTarget::EditAuthors),
                (edit_venue_rect(), UiTarget::EditVenue),
                (edit_year_rect(), UiTarget::EditYear),
                (edit_volume_rect(), UiTarget::EditVolume),
                (edit_pages_rect(), UiTarget::EditPages),
                (edit_doi_rect(), UiTarget::EditDoi),
                (edit_url_rect(), UiTarget::EditUrl),
                (edit_tags_rect(), UiTarget::EditTags),
                (edit_abstract_rect(), UiTarget::EditAbstract),
                (auto_citekey_rect(), UiTarget::AutoCitekey),
                (copy_bib_rect(), UiTarget::CopyBib),
            ];
            for (r, t) in edit_items {
                if r.contains_point(x, y) {
                    return Some(t);
                }
            }
        }
        InspectorTab::Notes => {
            let notes_items = [
                (edit_notes_rect(), UiTarget::EditNotes),
                (clear_notes_rect(), UiTarget::ClearNotes),
                (copy_ris_rect(), UiTarget::CopyRis),
                (copy_bib_notes_rect(), UiTarget::CopyBibNotes),
            ];
            for (r, t) in notes_items {
                if r.contains_point(x, y) {
                    return Some(t);
                }
            }
        }
    }

    None
}
