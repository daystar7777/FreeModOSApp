//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for NoteStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Exposes 50+ to 79 labeled interactive controls (strictly <= MAX_NODES = 96).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{sanitize_utf8, SemanticAction, SemanticOutcome, SemanticTree, VALUE_MAX};
use gui_core::Rect;

use crate::engine::{
    FocusTarget, Layout, NoteStudioState, RenameTarget, Ribbon1Btn, Ribbon2Btn, SidebarCrud,
    MAX_VIS_NOTEBOOKS, MAX_VIS_PAGES, MAX_VIS_SECTIONS,
};
use crate::model::{BlockKind, ThemeMode, ViewMode, BUILTIN_TAGS};

// ===========================================================================
// Stable Semantic Node IDs
// ===========================================================================

// Ribbon 1 (10..=21)
pub const ID_BTN_SAVE: u32 = 10;
pub const ID_BTN_LOAD: u32 = 11;
pub const ID_BTN_IMPORT_MD: u32 = 12;
pub const ID_BTN_EXPORT_MD: u32 = 13;
pub const ID_BTN_EXPORT_HTML: u32 = 14;
pub const ID_BTN_EXPORT_PDF: u32 = 15;
pub const ID_BTN_UNDO: u32 = 16;
pub const ID_BTN_REDO: u32 = 17;
pub const ID_BTN_VIEW_MODE: u32 = 18;
pub const ID_BTN_GRID: u32 = 19;
pub const ID_BTN_THEME: u32 = 20;
pub const ID_INPUT_PATH: u32 = 21;

// Ribbon 2 (22..=35)
pub const ID_BTN_ADD_NOTE: u32 = 22;
pub const ID_BTN_ADD_CHECKLIST: u32 = 23;
pub const ID_BTN_ADD_CODE: u32 = 24;
pub const ID_BTN_ADD_STICKY: u32 = 25;
pub const ID_BTN_ADD_TABLE: u32 = 26;
pub const ID_BTN_ADD_SKETCH: u32 = 27;
pub const ID_BTN_DEL_BLOCK: u32 = 28;
pub const ID_INPUT_SEARCH: u32 = 29;
pub const ID_BTN_CLEAR_SEARCH: u32 = 30;
pub const ID_TAG_FILTER_BASE: u32 = 31; // 31..=35 (All, #todo, #idea, #spec, #meeting)

// Sidebar Notebooks (40..=46)
pub const ID_BTN_ADD_NB: u32 = 40;
pub const ID_BTN_REN_NB: u32 = 41;
pub const ID_BTN_DEL_NB: u32 = 42;
pub const ID_NB_ROW_BASE: u32 = 43; // 43..=46

// Sidebar Sections (50..=56)
pub const ID_BTN_ADD_SEC: u32 = 50;
pub const ID_BTN_REN_SEC: u32 = 51;
pub const ID_BTN_DEL_SEC: u32 = 52;
pub const ID_SEC_ROW_BASE: u32 = 53; // 53..=56

// Sidebar Pages (60..=68)
pub const ID_BTN_ADD_PAGE: u32 = 60;
pub const ID_BTN_REN_PAGE: u32 = 61;
pub const ID_BTN_DEL_PAGE: u32 = 62;
pub const ID_PAGE_ROW_BASE: u32 = 63; // 63..=68

// Page Header (70..=74)
pub const ID_INPUT_HEADER_TITLE: u32 = 70;
pub const ID_PAGE_TAG_BASE: u32 = 71; // 71..=74

// Canvas & Inspector (76..=82)
pub const ID_CANVAS_DOC: u32 = 76;
pub const ID_INPUT_BLOCK_TITLE: u32 = 77;
pub const ID_INPUT_BLOCK_BODY: u32 = 78;
pub const ID_INSP_ACT_BASE: u32 = 79; // 79..=82

// Active Page Visible Blocks (90..=97)
pub const ID_BLOCK_BASE: u32 = 90;
pub const MAX_SEM_BLOCKS: usize = 8;

// Active Page Checklist Checkboxes (100..=109)
pub const ID_CHECKBOX_BASE: u32 = 100;
pub const MAX_SEM_CHECKBOXES: usize = 10;

// Status Bar (115..=116)
pub const ID_STATUS_LEFT: u32 = 115;
pub const ID_STATUS_RIGHT: u32 = 116;

/// Filesystem side effects requested by `handle_semantic_act`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub save_workspace: bool,
    pub load_workspace: bool,
    pub import_md: bool,
    pub export_md: bool,
    pub export_html: bool,
    pub export_pdf: bool,
}

fn visible_block_entries(state: &NoteStudioState) -> Vec<(usize, Rect)> {
    let vp = Layout::viewport_rect();
    let mut out = Vec::new();
    for bi in 0..state.active_page().blocks.len() {
        if out.len() >= MAX_SEM_BLOCKS {
            break;
        }
        if let Some(card) = state.card_screen_rect(bi) {
            let vis = card.intersect(vp);
            if vis.width() > 4 && vis.height() > 4 {
                out.push((bi, vis));
            }
        }
    }
    out
}

fn visible_checkbox_entries(state: &NoteStudioState) -> Vec<(usize, usize, Rect, String, bool)> {
    let vp = Layout::viewport_rect();
    let mut out = Vec::new();
    let page = state.active_page();
    for (bi, blk) in page.blocks.iter().enumerate() {
        let BlockKind::Checklist { items } = &blk.kind else {
            continue;
        };
        let Some(card) = state.card_screen_rect(bi) else {
            continue;
        };
        for (ii, it) in items.iter().enumerate() {
            if out.len() >= MAX_SEM_CHECKBOXES {
                return out;
            }
            let r = NoteStudioState::checklist_item_rect_for_card(card, ii)
                .intersect(card)
                .intersect(vp);
            if r.width() > 4 && r.height() > 4 {
                out.push((bi, ii, r, it.text.clone(), it.checked));
            }
        }
    }
    out
}

fn canvas_summary(state: &NoteStudioState) -> String {
    let page = state.active_page();
    let (done, total) = page.checklist_totals();
    let s = format!(
        "{} / {} / {} | {} cards | {}/{} tasks | {}",
        state.active_notebook().name,
        state.active_section().name,
        page.title,
        page.blocks.len(),
        done,
        total,
        state.view_mode.short_label()
    );
    sanitize_utf8(&s, VALUE_MAX)
}

pub fn build_semantic_tree(state: &NoteStudioState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Ribbon 1
    tree.button(ID_BTN_SAVE, Layout::ribbon1_btn(Ribbon1Btn::Save), "Save Workspace JSON", true, false);
    tree.button(ID_BTN_LOAD, Layout::ribbon1_btn(Ribbon1Btn::Load), "Load Workspace JSON", true, false);
    tree.button(ID_BTN_IMPORT_MD, Layout::ribbon1_btn(Ribbon1Btn::ImportMd), "Import Markdown or Text", true, false);
    tree.button(ID_BTN_EXPORT_MD, Layout::ribbon1_btn(Ribbon1Btn::ExportMd), "Export Markdown", true, false);
    tree.button(ID_BTN_EXPORT_HTML, Layout::ribbon1_btn(Ribbon1Btn::ExportHtml), "Export Standalone HTML", true, false);
    tree.button(ID_BTN_EXPORT_PDF, Layout::ribbon1_btn(Ribbon1Btn::ExportPdf), "Export Multi-Page PDF", true, false);
    tree.button(ID_BTN_UNDO, Layout::ribbon1_btn(Ribbon1Btn::Undo), "Undo", state.can_undo(), false);
    tree.button(ID_BTN_REDO, Layout::ribbon1_btn(Ribbon1Btn::Redo), "Redo", state.can_redo(), false);
    tree.button(
        ID_BTN_VIEW_MODE,
        Layout::ribbon1_btn(Ribbon1Btn::ViewMode),
        match state.view_mode {
            ViewMode::Canvas => "View Mode: Canvas",
            ViewMode::CleanPage => "View Mode: Clean Page",
        },
        true,
        state.view_mode == ViewMode::CleanPage,
    );
    let grid_lbl = format!("Canvas Grid: {}", state.grid.short_label());
    tree.button(
        ID_BTN_GRID,
        Layout::ribbon1_btn(Ribbon1Btn::Grid),
        &grid_lbl,
        state.view_mode == ViewMode::Canvas,
        false,
    );
    tree.button(
        ID_BTN_THEME,
        Layout::ribbon1_btn(Ribbon1Btn::Theme),
        match state.theme {
            ThemeMode::LightPaper => "Theme: Light Paper",
            ThemeMode::DarkStudio => "Theme: Dark Studio",
        },
        true,
        state.theme == ThemeMode::DarkStudio,
    );
    tree.textbox(
        ID_INPUT_PATH,
        Layout::path_input_rect(),
        "Workspace File Path",
        &state.workspace_path,
        state.focus == FocusTarget::PathInput,
    );

    // 2. Ribbon 2 (Block Insert + Search + Tag Filters)
    tree.button(ID_BTN_ADD_NOTE, Layout::ribbon2_btn(Ribbon2Btn::AddNote), "Add Rich Note Card", true, false);
    tree.button(ID_BTN_ADD_CHECKLIST, Layout::ribbon2_btn(Ribbon2Btn::AddChecklist), "Add Interactive Checklist", true, false);
    tree.button(ID_BTN_ADD_CODE, Layout::ribbon2_btn(Ribbon2Btn::AddCode), "Add Code Snippet Card", true, false);
    tree.button(ID_BTN_ADD_STICKY, Layout::ribbon2_btn(Ribbon2Btn::AddSticky), "Add Sticky Callout Card", true, false);
    tree.button(ID_BTN_ADD_TABLE, Layout::ribbon2_btn(Ribbon2Btn::AddTable), "Add Mini Table Card", true, false);
    tree.button(ID_BTN_ADD_SKETCH, Layout::ribbon2_btn(Ribbon2Btn::AddSketch), "Add Freehand Ink Sketch", true, false);
    tree.button(
        ID_BTN_DEL_BLOCK,
        Layout::ribbon2_btn(Ribbon2Btn::DeleteBlock),
        "Delete Selected Block",
        state.selected_block.is_some(),
        false,
    );
    tree.textbox(
        ID_INPUT_SEARCH,
        Layout::search_input_rect(),
        "Search All Notebooks",
        &state.search_query,
        state.focus == FocusTarget::SearchInput,
    );
    tree.button(
        ID_BTN_CLEAR_SEARCH,
        Layout::ribbon2_btn(Ribbon2Btn::ClearSearch),
        "Clear Search Filter",
        state.is_filtering(),
        false,
    );
    tree.button(
        ID_TAG_FILTER_BASE,
        Layout::tag_filter_rect(0),
        "Filter Tag: All",
        true,
        state.tag_filter.is_none(),
    );
    for (ti, &tag) in BUILTIN_TAGS.iter().enumerate() {
        let selected = state.tag_filter.as_deref() == Some(tag);
        let lbl = format!("Filter Tag: {tag}");
        tree.button(
            ID_TAG_FILTER_BASE + 1 + ti as u32,
            Layout::tag_filter_rect(ti + 1),
            &lbl,
            true,
            selected,
        );
    }

    // 3. Left Sidebar: Notebooks
    tree.button(ID_BTN_ADD_NB, Layout::sidebar_crud_rect(SidebarCrud::AddNotebook), "Add Notebook", true, false);
    tree.button(ID_BTN_REN_NB, Layout::sidebar_crud_rect(SidebarCrud::RenameNotebook), "Rename Notebook", true, state.rename_target == RenameTarget::Notebook);
    tree.button(
        ID_BTN_DEL_NB,
        Layout::sidebar_crud_rect(SidebarCrud::DeleteNotebook),
        "Delete Notebook",
        state.workspace.notebooks.len() > 1,
        false,
    );
    let nb_vis = state
        .workspace
        .notebooks
        .len()
        .saturating_sub(state.nb_scroll)
        .min(MAX_VIS_NOTEBOOKS);
    for slot in 0..nb_vis {
        let idx = state.nb_scroll + slot;
        let nb = &state.workspace.notebooks[idx];
        let val = format!("{} sections", nb.sections.len());
        tree.list_item(
            ID_NB_ROW_BASE + slot as u32,
            Layout::notebook_row_rect(slot),
            &format!("Notebook: {}", nb.name),
            &val,
            idx == state.nb_idx,
        );
    }

    // 4. Left Sidebar: Sections
    tree.button(ID_BTN_ADD_SEC, Layout::sidebar_crud_rect(SidebarCrud::AddSection), "Add Section", true, false);
    tree.button(ID_BTN_REN_SEC, Layout::sidebar_crud_rect(SidebarCrud::RenameSection), "Rename Section", true, state.rename_target == RenameTarget::Section);
    tree.button(
        ID_BTN_DEL_SEC,
        Layout::sidebar_crud_rect(SidebarCrud::DeleteSection),
        "Delete Section",
        state.active_notebook().sections.len() > 1,
        false,
    );
    let sec_vis = state
        .active_notebook()
        .sections
        .len()
        .saturating_sub(state.sec_scroll)
        .min(MAX_VIS_SECTIONS);
    for slot in 0..sec_vis {
        let idx = state.sec_scroll + slot;
        let sec = &state.active_notebook().sections[idx];
        tree.tab(
            ID_SEC_ROW_BASE + slot as u32,
            Layout::section_row_rect(slot),
            &format!("Section: {}", sec.name),
            idx == state.sec_idx,
            false,
        );
    }

    // 5. Left Sidebar: Pages
    tree.button(ID_BTN_ADD_PAGE, Layout::sidebar_crud_rect(SidebarCrud::AddPage), "Add Page", true, false);
    tree.button(ID_BTN_REN_PAGE, Layout::sidebar_crud_rect(SidebarCrud::RenamePage), "Rename Page", true, state.rename_target == RenameTarget::Page && state.focus == FocusTarget::HeaderTitleInput);
    tree.button(
        ID_BTN_DEL_PAGE,
        Layout::sidebar_crud_rect(SidebarCrud::DeletePage),
        "Delete Page",
        state.active_section().pages.len() > 1,
        false,
    );
    let filtered = state.filtered_pages();
    let p_vis = filtered
        .len()
        .saturating_sub(state.page_scroll)
        .min(MAX_VIS_PAGES);
    for slot in 0..p_vis {
        let pref = &filtered[state.page_scroll + slot];
        let page = &state.workspace.notebooks[pref.nb_idx].sections[pref.sec_idx].pages[pref.page_idx];
        let selected = pref.nb_idx == state.nb_idx
            && pref.sec_idx == state.sec_idx
            && pref.page_idx == state.page_idx;
        let meta = if page.tags.is_empty() {
            page.created_at.clone()
        } else {
            format!("{} {}", page.created_at, page.tags.join(" "))
        };
        tree.list_item(
            ID_PAGE_ROW_BASE + slot as u32,
            Layout::page_row_rect(slot),
            &format!("Page: {}", page.title),
            &meta,
            selected,
        );
    }

    // 6. Page Header (Title/Rename textbox + 4 Page Tag Toggles)
    let hdr_lbl = match state.rename_target {
        RenameTarget::Notebook => "Rename Notebook Input",
        RenameTarget::Section => "Rename Section Input",
        RenameTarget::Page => "Page Title",
    };
    tree.textbox(
        ID_INPUT_HEADER_TITLE,
        Layout::header_title_input_rect(),
        hdr_lbl,
        state.header_input_text(),
        state.focus == FocusTarget::HeaderTitleInput,
    );
    for (ti, &tag) in BUILTIN_TAGS.iter().enumerate() {
        let active = state.active_page().has_tag(tag);
        tree.button(
            ID_PAGE_TAG_BASE + ti as u32,
            Layout::page_tag_toggle_rect(ti),
            &format!("Toggle Page Tag {tag}"),
            true,
            active,
        );
    }

    // 7. Canvas Document + Inspector Bar
    tree.document(
        ID_CANVAS_DOC,
        Layout::viewport_rect(),
        "NoteStudio Canvas",
        &canvas_summary(state),
        state.focus == FocusTarget::CanvasBody,
    );
    tree.textbox(
        ID_INPUT_BLOCK_TITLE,
        Layout::block_title_input_rect(),
        "Active Block Title",
        &state.active_block_title(),
        state.focus == FocusTarget::BlockTitleInput,
    );
    tree.textbox(
        ID_INPUT_BLOCK_BODY,
        Layout::block_body_input_rect(),
        "Active Block Editor",
        &state.active_block_body_preview(),
        state.focus == FocusTarget::BlockBodyInput,
    );
    let insp_labels = state.inspector_action_labels();
    for (ai, &lbl) in insp_labels.iter().enumerate() {
        tree.button(
            ID_INSP_ACT_BASE + ai as u32,
            Layout::inspector_action_rect(ai),
            &format!("Block Action: {lbl}"),
            state.selected_block.is_some(),
            false,
        );
    }

    // 8. Visible Canvas Blocks (up to 8)
    for (slot, (bi, rect)) in visible_block_entries(state).into_iter().enumerate() {
        let blk = &state.active_page().blocks[bi];
        let lbl = format!("Card {} ({}): {}", bi + 1, blk.kind.kind_name(), blk.title);
        let snip = blk.summary_snippet();
        tree.list_item(
            ID_BLOCK_BASE + slot as u32,
            rect,
            &lbl,
            &snip,
            state.selected_block == Some(bi),
        );
    }

    // 9. Visible Interactive Checklist Checkboxes (up to 10)
    for (slot, (_bi, _ii, rect, text, checked)) in visible_checkbox_entries(state).into_iter().enumerate() {
        tree.checkbox(
            ID_CHECKBOX_BASE + slot as u32,
            rect,
            &format!("Task: {text}"),
            checked,
            true,
        );
    }

    // 10. Status Bar
    let dirty_s = if state.dirty { "Modified" } else { "Saved" };
    tree.label(
        ID_STATUS_LEFT,
        Layout::status_left_rect(),
        &format!("{dirty_s} | {}", state.status_msg),
    );
    let (done, total) = state.active_page().checklist_totals();
    tree.label(
        ID_STATUS_RIGHT,
        Layout::status_right_rect(),
        &format!(
            "{} > {} | {} cards | {}/{} tasks | {} | {}",
            state.active_notebook().name,
            state.active_section().name,
            state.active_page().blocks.len(),
            done,
            total,
            state.view_mode.short_label(),
            state.theme.short_label()
        ),
    );

    tree
}

pub fn handle_semantic_act(
    state: &mut NoteStudioState,
    node_id: u32,
    action: SemanticAction<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    match node_id {
        ID_BTN_SAVE => match action {
            SemanticAction::Invoke => {
                effects.save_workspace = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_LOAD => match action {
            SemanticAction::Invoke => {
                effects.load_workspace = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_IMPORT_MD => match action {
            SemanticAction::Invoke => {
                effects.import_md = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_EXPORT_MD => match action {
            SemanticAction::Invoke => {
                effects.export_md = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_EXPORT_HTML => match action {
            SemanticAction::Invoke => {
                effects.export_html = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_EXPORT_PDF => match action {
            SemanticAction::Invoke => {
                effects.export_pdf = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_UNDO => match action {
            SemanticAction::Invoke => {
                state.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_REDO => match action {
            SemanticAction::Invoke => {
                state.redo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_VIEW_MODE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.view_mode = state.view_mode.toggle();
                state.scroll_x = 0;
                state.scroll_y = 0;
                let lbl = state.view_mode.short_label();
                state.set_status(format!("Switched to {lbl} Mode"), false);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_GRID => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.grid = state.grid.next();
                let lbl = state.grid.short_label();
                state.set_status(format!("Canvas grid -> {lbl}"), false);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_THEME => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.theme = state.theme.toggle();
                let lbl = state.theme.short_label();
                state.set_status(format!("Theme -> {lbl}"), false);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_PATH => match action {
            SemanticAction::Focus => {
                state.focus = FocusTarget::PathInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.workspace_path = String::from(v.trim());
                state.focus = FocusTarget::PathInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_ADD_NOTE => invoke_only(action, || state.add_note_card()),
        ID_BTN_ADD_CHECKLIST => invoke_only(action, || state.add_checklist_card()),
        ID_BTN_ADD_CODE => invoke_only(action, || state.add_code_card()),
        ID_BTN_ADD_STICKY => invoke_only(action, || state.add_sticky_card()),
        ID_BTN_ADD_TABLE => invoke_only(action, || state.add_table_card()),
        ID_BTN_ADD_SKETCH => invoke_only(action, || state.add_sketch_card()),
        ID_BTN_DEL_BLOCK => invoke_only(action, || state.delete_selected_block()),
        ID_INPUT_SEARCH => match action {
            SemanticAction::Focus => {
                state.focus = FocusTarget::SearchInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_search_query(v);
                state.focus = FocusTarget::SearchInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CLEAR_SEARCH => invoke_only(action, || state.clear_search_and_filter()),
        id if (ID_TAG_FILTER_BASE..ID_TAG_FILTER_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                let slot = (id - ID_TAG_FILTER_BASE) as usize;
                if slot == 0 {
                    state.set_tag_filter(None);
                } else {
                    state.set_tag_filter(Some(BUILTIN_TAGS[slot - 1]));
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_ADD_NB => invoke_only(action, || state.add_notebook(None)),
        ID_BTN_REN_NB => invoke_only(action, || state.begin_rename(RenameTarget::Notebook)),
        ID_BTN_DEL_NB => invoke_only(action, || state.delete_active_notebook()),
        ID_BTN_ADD_SEC => invoke_only(action, || state.add_section(None)),
        ID_BTN_REN_SEC => invoke_only(action, || state.begin_rename(RenameTarget::Section)),
        ID_BTN_DEL_SEC => invoke_only(action, || state.delete_active_section()),
        ID_BTN_ADD_PAGE => invoke_only(action, || state.add_page(None)),
        ID_BTN_REN_PAGE => invoke_only(action, || state.begin_rename(RenameTarget::Page)),
        ID_BTN_DEL_PAGE => invoke_only(action, || state.delete_active_page()),
        id if (ID_NB_ROW_BASE..ID_NB_ROW_BASE + MAX_VIS_NOTEBOOKS as u32).contains(&id) => {
            let idx = state.nb_scroll + (id - ID_NB_ROW_BASE) as usize;
            if idx >= state.workspace.notebooks.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.select_notebook(idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (ID_SEC_ROW_BASE..ID_SEC_ROW_BASE + MAX_VIS_SECTIONS as u32).contains(&id) => {
            let idx = state.sec_scroll + (id - ID_SEC_ROW_BASE) as usize;
            if idx >= state.active_notebook().sections.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.select_section(idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (ID_PAGE_ROW_BASE..ID_PAGE_ROW_BASE + MAX_VIS_PAGES as u32).contains(&id) => {
            let filtered = state.filtered_pages();
            let idx = state.page_scroll + (id - ID_PAGE_ROW_BASE) as usize;
            let Some(pref) = filtered.get(idx) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.select_page_ref(pref);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        ID_INPUT_HEADER_TITLE => match action {
            SemanticAction::Focus => {
                state.focus = FocusTarget::HeaderTitleInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_header_input_text(v);
                state.rename_target = RenameTarget::Page;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_PAGE_TAG_BASE..ID_PAGE_TAG_BASE + BUILTIN_TAGS.len() as u32).contains(&id) => {
            let slot = (id - ID_PAGE_TAG_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.toggle_active_page_tag(BUILTIN_TAGS[slot]);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        ID_CANVAS_DOC => match action {
            SemanticAction::Focus | SemanticAction::Select => {
                state.focus = FocusTarget::CanvasBody;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_active_block_body(v);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_BLOCK_TITLE => match action {
            SemanticAction::Focus => {
                state.focus = FocusTarget::BlockTitleInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_active_block_title(v);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_BLOCK_BODY => match action {
            SemanticAction::Focus => {
                state.focus = FocusTarget::BlockBodyInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_active_block_body(v);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_INSP_ACT_BASE..ID_INSP_ACT_BASE + 4).contains(&id) => {
            let slot = (id - ID_INSP_ACT_BASE) as usize;
            invoke_only(action, || state.run_inspector_action(slot))
        }
        id if (ID_BLOCK_BASE..ID_BLOCK_BASE + MAX_SEM_BLOCKS as u32).contains(&id) => {
            let slot = (id - ID_BLOCK_BASE) as usize;
            let entries = visible_block_entries(state);
            let Some(&(bi, _)) = entries.get(slot) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.selected_block = Some(bi);
                    state.focus = FocusTarget::CanvasBody;
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(v) => {
                    state.selected_block = Some(bi);
                    state.set_active_block_body(v);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (ID_CHECKBOX_BASE..ID_CHECKBOX_BASE + MAX_SEM_CHECKBOXES as u32).contains(&id) => {
            let slot = (id - ID_CHECKBOX_BASE) as usize;
            let entries = visible_checkbox_entries(state);
            let Some(&(bi, ii, _, _, _)) = entries.get(slot) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    state.toggle_checklist_item(bi, ii);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}

fn invoke_only<F: FnOnce()>(action: SemanticAction<'_>, f: F) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke | SemanticAction::Toggle => {
            f();
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}
