//! OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT`
//! dispatcher for NoteStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Exposes `NID_APP_CTL` (`id=1`), `ScrollArea` containers with `parent_id`, `Role::Canvas`,
//! `Role::Slider`, explicit `CAP_*` bits, and 50+ labeled interactive controls (strictly <= 120).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, sanitize_utf8,
    verb_eq, CommandSpec, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_COMMAND, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_CHECKED, ST_ENABLED,
    ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE, VALUE_MAX,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::engine::{
    FocusTarget, Layout, NoteStudioState, RenameTarget, Ribbon1Btn, Ribbon2Btn, SidebarCrud,
    MAX_VIS_NOTEBOOKS, MAX_VIS_PAGES, MAX_VIS_SECTIONS, RIBBON1_TOP, WIN_W,
};
use crate::model::{BlockKind, CanvasGrid, ThemeMode, ViewMode, BUILTIN_TAGS};

// ===========================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved; 10..=116 globally unique)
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

// Sidebar Notebooks (39..=46)
pub const ID_NB_SCROLL: u32 = 39; // ScrollArea parent for notebooks
pub const ID_BTN_ADD_NB: u32 = 40;
pub const ID_BTN_REN_NB: u32 = 41;
pub const ID_BTN_DEL_NB: u32 = 42;
pub const ID_NB_ROW_BASE: u32 = 43; // 43..=46

// Sidebar Sections (49..=56)
pub const ID_SEC_SCROLL: u32 = 49; // ScrollArea parent for sections
pub const ID_BTN_ADD_SEC: u32 = 50;
pub const ID_BTN_REN_SEC: u32 = 51;
pub const ID_BTN_DEL_SEC: u32 = 52;
pub const ID_SEC_ROW_BASE: u32 = 53; // 53..=56

// Sidebar Pages (59..=68)
pub const ID_PAGE_SCROLL: u32 = 59; // ScrollArea parent for pages
pub const ID_BTN_ADD_PAGE: u32 = 60;
pub const ID_BTN_REN_PAGE: u32 = 61;
pub const ID_BTN_DEL_PAGE: u32 = 62;
pub const ID_PAGE_ROW_BASE: u32 = 63; // 63..=68

// Page Header (70..=74)
pub const ID_INPUT_HEADER_TITLE: u32 = 70;
pub const ID_PAGE_TAG_BASE: u32 = 71; // 71..=74

// Canvas, Scrollbar Slider & Inspector (76..=84)
pub const ID_CANVAS_DOC: u32 = 76; // Role::Canvas (parent of blocks & checkboxes)
pub const ID_INPUT_BLOCK_TITLE: u32 = 77;
pub const ID_INPUT_BLOCK_BODY: u32 = 78;
pub const ID_INSP_ACT_BASE: u32 = 79; // 79..=82
pub const ID_SCROLL_SLIDER: u32 = 84; // Role::Slider for vertical viewport scroll

// Active Page Visible Blocks (90..=97)
pub const ID_BLOCK_BASE: u32 = 90;
pub const MAX_SEM_BLOCKS: usize = 8;

// Active Page Checklist Checkboxes (100..=109)
pub const ID_CHECKBOX_BASE: u32 = 100;
pub const MAX_SEM_CHECKBOXES: usize = 10;

// Status Bar (115..=116)
pub const ID_STATUS_LEFT: u32 = 115;
pub const ID_STATUS_RIGHT: u32 = 116;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "nb.select",
        args: "<idx|name>",
        summary: "Select notebook by index or name",
    },
    CommandSpec {
        verb: "nb.add",
        args: "[name]",
        summary: "Create a new notebook",
    },
    CommandSpec {
        verb: "nb.rename",
        args: "<name>",
        summary: "Rename active notebook",
    },
    CommandSpec {
        verb: "nb.delete",
        args: "",
        summary: "Delete active notebook",
    },
    CommandSpec {
        verb: "sec.select",
        args: "<idx|name>",
        summary: "Select section in active notebook",
    },
    CommandSpec {
        verb: "sec.add",
        args: "[name]",
        summary: "Create a new section",
    },
    CommandSpec {
        verb: "sec.rename",
        args: "<name>",
        summary: "Rename active section",
    },
    CommandSpec {
        verb: "sec.delete",
        args: "",
        summary: "Delete active section",
    },
    CommandSpec {
        verb: "page.select",
        args: "<idx|title>",
        summary: "Select page from visible/filtered list",
    },
    CommandSpec {
        verb: "page.add",
        args: "[title]",
        summary: "Create a new page in active section",
    },
    CommandSpec {
        verb: "page.rename",
        args: "<title>",
        summary: "Rename active page title",
    },
    CommandSpec {
        verb: "page.delete",
        args: "",
        summary: "Delete active page",
    },
    CommandSpec {
        verb: "page.tag",
        args: "<#todo|#idea|#spec|#meeting>",
        summary: "Toggle tag on active page",
    },
    CommandSpec {
        verb: "block.add",
        args: "<note|checklist|code|sticky|table|sketch>",
        summary: "Insert new block card on active page",
    },
    CommandSpec {
        verb: "block.select",
        args: "<idx>",
        summary: "Select block card by 0-based index",
    },
    CommandSpec {
        verb: "block.title",
        args: "<TEXT>",
        summary: "Set active block title",
    },
    CommandSpec {
        verb: "block.body",
        args: "<TEXT>",
        summary: "Set active block markdown or body text",
    },
    CommandSpec {
        verb: "block.move",
        args: "x=<N> y=<N>",
        summary: "Move active block card on canvas",
    },
    CommandSpec {
        verb: "block.resize",
        args: "w=<N> h=<N>",
        summary: "Resize active block card on canvas",
    },
    CommandSpec {
        verb: "block.action",
        args: "<0..3>",
        summary: "Invoke active block inspector action",
    },
    CommandSpec {
        verb: "block.delete",
        args: "",
        summary: "Delete selected block card",
    },
    CommandSpec {
        verb: "task.toggle",
        args: "<block_idx> <item_idx>",
        summary: "Toggle checklist task completion",
    },
    CommandSpec {
        verb: "search",
        args: "<QUERY>",
        summary: "Full-text search across all notebooks",
    },
    CommandSpec {
        verb: "search.clear",
        args: "",
        summary: "Clear search query and tag filter",
    },
    CommandSpec {
        verb: "tag.filter",
        args: "<all|#todo|#idea|#spec|#meeting>",
        summary: "Filter pages by tag across notebooks",
    },
    CommandSpec {
        verb: "view",
        args: "<canvas|page|toggle>",
        summary: "Switch Canvas or Clean Page mode",
    },
    CommandSpec {
        verb: "grid",
        args: "<dots|ruled|blank|next>",
        summary: "Set or cycle canvas background grid",
    },
    CommandSpec {
        verb: "theme",
        args: "<light|dark|toggle>",
        summary: "Switch Light Paper or Dark Studio theme",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last workspace edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone workspace edit",
    },
    CommandSpec {
        verb: "path",
        args: "<PATH>",
        summary: "Set workspace file path",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save workspace JSON file",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load workspace JSON file",
    },
    CommandSpec {
        verb: "import.md",
        args: "",
        summary: "Import Markdown or text file as new page",
    },
    CommandSpec {
        verb: "export",
        args: "<md|html|pdf>",
        summary: "Export active page/notebook as MD, HTML, or PDF",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom|+N|-N> [target=canvas|nb|sec|page]",
        summary: "Scroll canvas or sidebar list",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show NoteStudio command summary",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh active notebook, page, and log status",
    },
];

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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for NoteStudio Pro.
pub fn schema_json(state: &NoteStudioState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("notestudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge inner domain log entries recorded during a semantic handler back into the main logger.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, act_id: u32) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { act_id },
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

fn max_canvas_scroll_y(state: &NoteStudioState) -> i32 {
    let vp_h = Layout::viewport_rect().height();
    (state.total_content_height() - vp_h).max(0)
}

pub fn build_semantic_tree(state: &NoteStudioState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar rect)
    tree.app_control(
        Rect::from_xywh(0, 0, WIN_W as i32, RIBBON1_TOP),
        "NoteStudio Pro Control",
        &canvas_summary(state),
    );

    // 1. Ribbon 1
    tree.button(
        ID_BTN_SAVE,
        Layout::ribbon1_btn(Ribbon1Btn::Save),
        "Save Workspace JSON",
        true,
        false,
    );
    tree.button(
        ID_BTN_LOAD,
        Layout::ribbon1_btn(Ribbon1Btn::Load),
        "Load Workspace JSON",
        true,
        false,
    );
    tree.button(
        ID_BTN_IMPORT_MD,
        Layout::ribbon1_btn(Ribbon1Btn::ImportMd),
        "Import Markdown or Text",
        true,
        false,
    );
    tree.button(
        ID_BTN_EXPORT_MD,
        Layout::ribbon1_btn(Ribbon1Btn::ExportMd),
        "Export Markdown",
        true,
        false,
    );
    tree.button(
        ID_BTN_EXPORT_HTML,
        Layout::ribbon1_btn(Ribbon1Btn::ExportHtml),
        "Export Standalone HTML",
        true,
        false,
    );
    tree.button(
        ID_BTN_EXPORT_PDF,
        Layout::ribbon1_btn(Ribbon1Btn::ExportPdf),
        "Export Multi-Page PDF",
        true,
        false,
    );
    tree.button(
        ID_BTN_UNDO,
        Layout::ribbon1_btn(Ribbon1Btn::Undo),
        "Undo",
        state.can_undo(),
        false,
    );
    tree.button(
        ID_BTN_REDO,
        Layout::ribbon1_btn(Ribbon1Btn::Redo),
        "Redo",
        state.can_redo(),
        false,
    );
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
    tree.button(
        ID_BTN_ADD_NOTE,
        Layout::ribbon2_btn(Ribbon2Btn::AddNote),
        "Add Rich Note Card",
        true,
        false,
    );
    tree.button(
        ID_BTN_ADD_CHECKLIST,
        Layout::ribbon2_btn(Ribbon2Btn::AddChecklist),
        "Add Interactive Checklist",
        true,
        false,
    );
    tree.button(
        ID_BTN_ADD_CODE,
        Layout::ribbon2_btn(Ribbon2Btn::AddCode),
        "Add Code Snippet Card",
        true,
        false,
    );
    tree.button(
        ID_BTN_ADD_STICKY,
        Layout::ribbon2_btn(Ribbon2Btn::AddSticky),
        "Add Sticky Callout Card",
        true,
        false,
    );
    tree.button(
        ID_BTN_ADD_TABLE,
        Layout::ribbon2_btn(Ribbon2Btn::AddTable),
        "Add Mini Table Card",
        true,
        false,
    );
    tree.button(
        ID_BTN_ADD_SKETCH,
        Layout::ribbon2_btn(Ribbon2Btn::AddSketch),
        "Add Freehand Ink Sketch",
        true,
        false,
    );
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

    // 3. Left Sidebar: Notebooks (ScrollArea + CRUD + rows)
    tree.button(
        ID_BTN_ADD_NB,
        Layout::sidebar_crud_rect(SidebarCrud::AddNotebook),
        "Add Notebook",
        true,
        false,
    );
    tree.button(
        ID_BTN_REN_NB,
        Layout::sidebar_crud_rect(SidebarCrud::RenameNotebook),
        "Rename Notebook",
        true,
        state.rename_target == RenameTarget::Notebook,
    );
    tree.button(
        ID_BTN_DEL_NB,
        Layout::sidebar_crud_rect(SidebarCrud::DeleteNotebook),
        "Delete Notebook",
        state.workspace.notebooks.len() > 1,
        false,
    );
    let nb_summary = format!(
        "{}/{} (scroll {})",
        state.nb_idx + 1,
        state.workspace.notebooks.len(),
        state.nb_scroll
    );
    tree.scrollarea(
        ID_NB_SCROLL,
        Layout::notebook_zone(),
        "Notebooks List",
        &nb_summary,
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
        tree.list_item_in(
            ID_NB_ROW_BASE + slot as u32,
            ID_NB_SCROLL,
            Layout::notebook_row_rect(slot),
            &format!("Notebook: {}", nb.name),
            &val,
            idx == state.nb_idx,
        );
    }

    // 4. Left Sidebar: Sections (ScrollArea + CRUD + section tabs)
    tree.button(
        ID_BTN_ADD_SEC,
        Layout::sidebar_crud_rect(SidebarCrud::AddSection),
        "Add Section",
        true,
        false,
    );
    tree.button(
        ID_BTN_REN_SEC,
        Layout::sidebar_crud_rect(SidebarCrud::RenameSection),
        "Rename Section",
        true,
        state.rename_target == RenameTarget::Section,
    );
    tree.button(
        ID_BTN_DEL_SEC,
        Layout::sidebar_crud_rect(SidebarCrud::DeleteSection),
        "Delete Section",
        state.active_notebook().sections.len() > 1,
        false,
    );
    let sec_summary = format!(
        "{}/{} (scroll {})",
        state.sec_idx + 1,
        state.active_notebook().sections.len(),
        state.sec_scroll
    );
    tree.scrollarea(
        ID_SEC_SCROLL,
        Layout::section_zone(),
        "Sections List",
        &sec_summary,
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
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT;
        if idx == state.sec_idx {
            st |= ST_SELECTED;
        }
        tree.push_child(
            ID_SEC_ROW_BASE + slot as u32,
            ID_SEC_SCROLL,
            Role::Tab,
            st,
            Layout::section_row_rect(slot),
            &format!("Section: {}", sec.name),
            "",
        );
    }

    // 5. Left Sidebar: Pages (ScrollArea + CRUD + page rows)
    tree.button(
        ID_BTN_ADD_PAGE,
        Layout::sidebar_crud_rect(SidebarCrud::AddPage),
        "Add Page",
        true,
        false,
    );
    tree.button(
        ID_BTN_REN_PAGE,
        Layout::sidebar_crud_rect(SidebarCrud::RenamePage),
        "Rename Page",
        true,
        state.rename_target == RenameTarget::Page && state.focus == FocusTarget::HeaderTitleInput,
    );
    tree.button(
        ID_BTN_DEL_PAGE,
        Layout::sidebar_crud_rect(SidebarCrud::DeletePage),
        "Delete Page",
        state.active_section().pages.len() > 1,
        false,
    );
    let filtered = state.filtered_pages();
    let page_summary = format!("{} pages (scroll {})", filtered.len(), state.page_scroll);
    tree.scrollarea(
        ID_PAGE_SCROLL,
        Layout::page_zone(),
        "Pages List",
        &page_summary,
    );
    let p_vis = filtered
        .len()
        .saturating_sub(state.page_scroll)
        .min(MAX_VIS_PAGES);
    for slot in 0..p_vis {
        let pref = &filtered[state.page_scroll + slot];
        let page =
            &state.workspace.notebooks[pref.nb_idx].sections[pref.sec_idx].pages[pref.page_idx];
        let selected = pref.nb_idx == state.nb_idx
            && pref.sec_idx == state.sec_idx
            && pref.page_idx == state.page_idx;
        let meta = if page.tags.is_empty() {
            page.created_at.clone()
        } else {
            format!("{} {}", page.created_at, page.tags.join(" "))
        };
        tree.list_item_in(
            ID_PAGE_ROW_BASE + slot as u32,
            ID_PAGE_SCROLL,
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

    // 7. Canvas (`Role::Canvas`), Scroll Slider (`Role::Slider`), & Inspector Bar
    let mut canvas_st =
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SCROLL | CAP_SET_VALUE;
    if state.focus == FocusTarget::CanvasBody {
        canvas_st |= ST_FOCUSED;
    }
    tree.push_child(
        ID_CANVAS_DOC,
        0,
        Role::Canvas,
        canvas_st,
        Layout::viewport_rect(),
        "NoteStudio Canvas",
        &canvas_summary(state),
    );

    let max_s = max_canvas_scroll_y(state);
    let scroll_val = format!("{}px / {}px", state.scroll_y, max_s);
    tree.slider(
        ID_SCROLL_SLIDER,
        Layout::scrollbar_rect(),
        "Canvas Scroll Position",
        &scroll_val,
        true,
        false,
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

    // 8. Visible Canvas Blocks (up to 8, parent = ID_CANVAS_DOC)
    for (slot, (bi, rect)) in visible_block_entries(state).into_iter().enumerate() {
        let blk = &state.active_page().blocks[bi];
        let lbl = format!("Card {} ({}): {}", bi + 1, blk.kind.kind_name(), blk.title);
        let snip = blk.summary_snippet();
        tree.list_item_in(
            ID_BLOCK_BASE + slot as u32,
            ID_CANVAS_DOC,
            rect,
            &lbl,
            &snip,
            state.selected_block == Some(bi),
        );
    }

    // 9. Visible Interactive Checklist Checkboxes (up to 10, parent = ID_CANVAS_DOC)
    for (slot, (_bi, _ii, rect, text, checked)) in
        visible_checkbox_entries(state).into_iter().enumerate()
    {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE;
        if checked {
            st |= ST_CHECKED;
        }
        tree.push_child(
            ID_CHECKBOX_BASE + slot as u32,
            ID_CANVAS_DOC,
            Role::Checkbox,
            st,
            rect,
            &format!("Task: {text}"),
            "",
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

// ===========================================================================
// Scroll & Command Helpers
// ===========================================================================

fn scroll_canvas_dir(state: &mut NoteStudioState, dir: &str) -> bool {
    let s = dir.trim();
    if s.is_empty() {
        return false;
    }
    let max_s = max_canvas_scroll_y(state);
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("dec") {
        state.scroll_viewport(-60);
        return true;
    }
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("inc") {
        state.scroll_viewport(60);
        return true;
    }
    if s.eq_ignore_ascii_case("page_up") || s.eq_ignore_ascii_case("pgup") {
        state.scroll_viewport(-220);
        return true;
    }
    if s.eq_ignore_ascii_case("page_down") || s.eq_ignore_ascii_case("pgdn") {
        state.scroll_viewport(220);
        return true;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") || s.eq_ignore_ascii_case("min") {
        state.scroll_y = 0;
        return true;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") || s.eq_ignore_ascii_case("max") {
        state.scroll_y = max_s;
        return true;
    }
    if let Some(next) = parse_adjust_delta(s, state.scroll_y, 60, 0, max_s) {
        state.scroll_y = next;
        return true;
    }
    false
}

fn scroll_list_offset(cur: &mut usize, max_s: usize, dir: &str) -> bool {
    let s = dir.trim();
    if s.is_empty() {
        return false;
    }
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("dec") || s.eq_ignore_ascii_case("page_up") {
        *cur = cur.saturating_sub(1);
        return true;
    }
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("inc") || s.eq_ignore_ascii_case("page_down") {
        *cur = (*cur + 1).min(max_s);
        return true;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") || s.eq_ignore_ascii_case("min") {
        *cur = 0;
        return true;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") || s.eq_ignore_ascii_case("max") {
        *cur = max_s;
        return true;
    }
    if let Some(next) = parse_adjust_delta(s, *cur as i32, 1, 0, max_s as i32) {
        *cur = next as usize;
        return true;
    }
    false
}

fn normalize_tag_arg(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().to_ascii_lowercase();
    let with_hash = if lower.starts_with('#') {
        lower
    } else {
        format!("#{lower}")
    };
    BUILTIN_TAGS.iter().copied().find(|&t| t == with_hash)
}

fn handle_app_command(
    state: &mut NoteStudioState,
    raw: &str,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    // Notebooks
    if verb_eq(verb, "nb.select") {
        let sel = parse_kv_arg(args, "idx")
            .or_else(|| parse_kv_arg(args, "name"))
            .unwrap_or(args)
            .trim();
        if sel.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let idx = if let Ok(i) = sel.parse::<usize>() {
            (i < state.workspace.notebooks.len()).then_some(i)
        } else {
            let needle = sel.to_ascii_lowercase();
            state
                .workspace
                .notebooks
                .iter()
                .position(|n| n.name.to_ascii_lowercase().contains(&needle))
        };
        return match idx {
            Some(i) => {
                state.select_notebook(i);
                SemanticOutcome::Ok
            }
            None => SemanticOutcome::Unsupported,
        };
    }
    if verb_eq(verb, "nb.add") {
        let name = parse_kv_arg(args, "name").unwrap_or(args).trim();
        state.add_notebook(if name.is_empty() { None } else { Some(name) });
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "nb.rename") {
        let name = parse_kv_arg(args, "name").unwrap_or(args).trim();
        if name.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.begin_rename(RenameTarget::Notebook);
        state.set_header_input_text(name);
        state.rename_target = RenameTarget::Page;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "nb.delete") {
        state.delete_active_notebook();
        return SemanticOutcome::Ok;
    }

    // Sections
    if verb_eq(verb, "sec.select") {
        let sel = parse_kv_arg(args, "idx")
            .or_else(|| parse_kv_arg(args, "name"))
            .unwrap_or(args)
            .trim();
        if sel.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let idx = if let Ok(i) = sel.parse::<usize>() {
            (i < state.active_notebook().sections.len()).then_some(i)
        } else {
            let needle = sel.to_ascii_lowercase();
            state
                .active_notebook()
                .sections
                .iter()
                .position(|s| s.name.to_ascii_lowercase().contains(&needle))
        };
        return match idx {
            Some(i) => {
                state.select_section(i);
                SemanticOutcome::Ok
            }
            None => SemanticOutcome::Unsupported,
        };
    }
    if verb_eq(verb, "sec.add") {
        let name = parse_kv_arg(args, "name").unwrap_or(args).trim();
        state.add_section(if name.is_empty() { None } else { Some(name) });
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "sec.rename") {
        let name = parse_kv_arg(args, "name").unwrap_or(args).trim();
        if name.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.begin_rename(RenameTarget::Section);
        state.set_header_input_text(name);
        state.rename_target = RenameTarget::Page;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "sec.delete") {
        state.delete_active_section();
        return SemanticOutcome::Ok;
    }

    // Pages
    if verb_eq(verb, "page.select") {
        let sel = parse_kv_arg(args, "idx")
            .or_else(|| parse_kv_arg(args, "title"))
            .unwrap_or(args)
            .trim();
        if sel.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let filtered = state.filtered_pages();
        let chosen = if let Ok(i) = sel.parse::<usize>() {
            filtered.get(i).cloned()
        } else {
            let needle = sel.to_ascii_lowercase();
            filtered.into_iter().find(|pref| {
                let p = &state.workspace.notebooks[pref.nb_idx].sections[pref.sec_idx].pages
                    [pref.page_idx];
                p.title.to_ascii_lowercase().contains(&needle)
            })
        };
        return match chosen {
            Some(pref) => {
                state.select_page_ref(&pref);
                SemanticOutcome::Ok
            }
            None => SemanticOutcome::Unsupported,
        };
    }
    if verb_eq(verb, "page.add") {
        let title = parse_kv_arg(args, "title").unwrap_or(args).trim();
        state.add_page(if title.is_empty() { None } else { Some(title) });
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "page.rename") {
        let title = parse_kv_arg(args, "title").unwrap_or(args).trim();
        if title.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.begin_rename(RenameTarget::Page);
        state.set_header_input_text(title);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "page.delete") {
        state.delete_active_page();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "page.tag") {
        let Some(tag) = normalize_tag_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.toggle_active_page_tag(tag);
        return SemanticOutcome::Ok;
    }

    // Blocks / Markdown / Canvas Cards
    if verb_eq(verb, "block.add") {
        match args.trim().to_ascii_lowercase().as_str() {
            "note" | "markdown" | "md" => state.add_note_card(),
            "checklist" | "tasks" | "todo" => state.add_checklist_card(),
            "code" => state.add_code_card(),
            "sticky" | "callout" => state.add_sticky_card(),
            "table" => state.add_table_card(),
            "sketch" | "ink" => state.add_sketch_card(),
            _ => return SemanticOutcome::Unsupported,
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "block.select") {
        let raw_idx = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = raw_idx.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= state.active_page().blocks.len() {
            return SemanticOutcome::Unsupported;
        }
        state.selected_block = Some(idx);
        state.focus = FocusTarget::CanvasBody;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "block.title") {
        let text = parse_kv_arg(args, "text").unwrap_or(args).trim();
        if text.is_empty() || state.selected_block.is_none() {
            return SemanticOutcome::Unsupported;
        }
        state.set_active_block_title(text);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "block.body") {
        let text = parse_kv_arg(args, "text").unwrap_or(args);
        if state.selected_block.is_none() {
            return SemanticOutcome::Unsupported;
        }
        state.set_active_block_body(text);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "block.move") {
        let Some(bi) = state.selected_block else {
            return SemanticOutcome::Unsupported;
        };
        let Some(x) = parse_kv_arg(args, "x").and_then(|s| s.parse::<i32>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(y) = parse_kv_arg(args, "y").and_then(|s| s.parse::<i32>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        state.move_block_to(bi, x, y);
        state.set_status(format!("Moved block #{bi} to ({x}, {y})"), false);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "block.resize") {
        let Some(bi) = state.selected_block else {
            return SemanticOutcome::Unsupported;
        };
        let Some(w) = parse_kv_arg(args, "w").and_then(|s| s.parse::<i32>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(h) = parse_kv_arg(args, "h").and_then(|s| s.parse::<i32>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        state.resize_block_to(bi, w, h);
        state.set_status(format!("Resized block #{bi} to {w}x{h}"), false);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "block.action") {
        let Ok(slot) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if slot >= 4 || state.selected_block.is_none() {
            return SemanticOutcome::Unsupported;
        }
        state.run_inspector_action(slot);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "block.delete") {
        if state.selected_block.is_none() {
            return SemanticOutcome::Unsupported;
        }
        state.delete_selected_block();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "task.toggle") {
        let mut parts = args.split_whitespace();
        let Some(bi) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(ii) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        return if state.toggle_checklist_item(bi, ii) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    // Search & Tags
    if verb_eq(verb, "search") {
        let q = parse_kv_arg(args, "query").unwrap_or(args);
        state.set_search_query(q);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "search.clear") {
        state.clear_search_and_filter();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "tag.filter") {
        let s = args.trim();
        if s.is_empty() || s.eq_ignore_ascii_case("all") || s.eq_ignore_ascii_case("none") {
            state.set_tag_filter(None);
            return SemanticOutcome::Ok;
        }
        let Some(tag) = normalize_tag_arg(s) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_tag_filter(Some(tag));
        return SemanticOutcome::Ok;
    }

    // View / Grid / Theme / Undo / Redo
    if verb_eq(verb, "view") {
        let next = match args.trim().to_ascii_lowercase().as_str() {
            "canvas" => Some(ViewMode::Canvas),
            "page" | "clean" | "clean_page" => Some(ViewMode::CleanPage),
            "" | "toggle" => Some(state.view_mode.toggle()),
            _ => None,
        };
        return match next {
            Some(m) => {
                state.view_mode = m;
                state.scroll_x = 0;
                state.scroll_y = 0;
                state.set_status(format!("Switched to {} Mode", m.short_label()), false);
                SemanticOutcome::Ok
            }
            None => SemanticOutcome::Unsupported,
        };
    }
    if verb_eq(verb, "grid") {
        let next = match args.trim().to_ascii_lowercase().as_str() {
            "dots" => Some(CanvasGrid::Dots),
            "ruled" | "lines" => Some(CanvasGrid::Ruled),
            "blank" | "off" | "none" => Some(CanvasGrid::Blank),
            "" | "next" | "cycle" => Some(state.grid.next()),
            _ => None,
        };
        return match next {
            Some(g) => {
                state.grid = g;
                state.set_status(format!("Canvas grid -> {}", g.short_label()), false);
                SemanticOutcome::Ok
            }
            None => SemanticOutcome::Unsupported,
        };
    }
    if verb_eq(verb, "theme") {
        let next = match args.trim().to_ascii_lowercase().as_str() {
            "light" | "paper" => Some(ThemeMode::LightPaper),
            "dark" | "studio" => Some(ThemeMode::DarkStudio),
            "" | "toggle" => Some(state.theme.toggle()),
            _ => None,
        };
        return match next {
            Some(t) => {
                state.theme = t;
                state.set_status(format!("Theme -> {}", t.short_label()), false);
                SemanticOutcome::Ok
            }
            None => SemanticOutcome::Unsupported,
        };
    }
    if verb_eq(verb, "undo") {
        state.undo();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        state.redo();
        return SemanticOutcome::Ok;
    }

    // Files / Import / Export
    if verb_eq(verb, "path") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.workspace_path = String::from(p);
        state.set_status(format!("Workspace path -> {p}"), false);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "save") {
        effects.save_workspace = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "load") {
        effects.load_workspace = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "import.md") || verb_eq(verb, "import") {
        effects.import_md = true;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export") {
        match args.trim().to_ascii_lowercase().as_str() {
            "md" | "markdown" => effects.export_md = true,
            "html" => effects.export_html = true,
            "pdf" => effects.export_pdf = true,
            _ => return SemanticOutcome::Unsupported,
        }
        return SemanticOutcome::Ok;
    }

    // Scroll
    if verb_eq(verb, "scroll") {
        let target = parse_kv_arg(args, "target").unwrap_or("");
        let (dir_tok, _) = parse_command_line(args);
        let dir = parse_kv_arg(args, "dir").unwrap_or(dir_tok);
        let ok = if target.eq_ignore_ascii_case("nb") || target.eq_ignore_ascii_case("notebooks") {
            let max_s = state.workspace.notebooks.len().saturating_sub(1);
            scroll_list_offset(&mut state.nb_scroll, max_s, dir)
        } else if target.eq_ignore_ascii_case("sec") || target.eq_ignore_ascii_case("sections") {
            let max_s = state.active_notebook().sections.len().saturating_sub(1);
            scroll_list_offset(&mut state.sec_scroll, max_s, dir)
        } else if target.eq_ignore_ascii_case("page") || target.eq_ignore_ascii_case("pages") {
            let max_s = state.filtered_pages().len().saturating_sub(1);
            scroll_list_offset(&mut state.page_scroll, max_s, dir)
        } else {
            scroll_canvas_dir(state, dir)
        };
        return if ok {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    // Introspection: help / schema / status
    if verb_eq(verb, "help") {
        state.set_status(
            format!(
                "Commands ({}): nb.*, sec.*, page.*, block.*, task.toggle, search, tag.filter, view, grid, theme, undo/redo, save/load, import.md, export <md|html|pdf>, scroll, schema, status",
                COMMANDS.len()
            ),
            false,
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let js = schema_json(state);
        let tree = build_semantic_tree(state);
        state.set_status(
            format!(
                "Schema v3: {} cmds, {} nodes, {} B",
                COMMANDS.len(),
                tree.len(),
                js.len()
            ),
            false,
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        let sum = canvas_summary(state);
        let log_sum = state.sem_log.summary_text();
        if log_sum.is_empty() {
            state.set_status(sum, false);
        } else {
            state.set_status(format!("{sum} | log: {log_sum}"), false);
        }
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

pub fn handle_semantic_act(
    state: &mut NoteStudioState,
    node_id: u32,
    action: SemanticAction<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                handle_app_command(state, cmd, effects)
            }
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                handle_app_command(state, "status", effects)
            }
            SemanticAction::Toggle => {
                state.view_mode = state.view_mode.toggle();
                state.scroll_x = 0;
                state.scroll_y = 0;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if scroll_canvas_dir(state, dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
        };
    }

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
        ID_NB_SCROLL => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                let max_s = state.workspace.notebooks.len().saturating_sub(1);
                if scroll_list_offset(&mut state.nb_scroll, max_s, dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_SEC_SCROLL => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                let max_s = state.active_notebook().sections.len().saturating_sub(1);
                if scroll_list_offset(&mut state.sec_scroll, max_s, dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_PAGE_SCROLL => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                let max_s = state.filtered_pages().len().saturating_sub(1);
                if scroll_list_offset(&mut state.page_scroll, max_s, dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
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
                SemanticAction::Scroll(dir) => {
                    let max_s = state.workspace.notebooks.len().saturating_sub(1);
                    if scroll_list_offset(&mut state.nb_scroll, max_s, dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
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
                SemanticAction::Scroll(dir) => {
                    let max_s = state.active_notebook().sections.len().saturating_sub(1);
                    if scroll_list_offset(&mut state.sec_scroll, max_s, dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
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
                SemanticAction::Scroll(dir) => {
                    let max_s = filtered.len().saturating_sub(1);
                    if scroll_list_offset(&mut state.page_scroll, max_s, dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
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
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if scroll_canvas_dir(state, dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Command(cmd) => handle_app_command(state, cmd, effects),
            _ => SemanticOutcome::Unsupported,
        },
        ID_SCROLL_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) | SemanticAction::Scroll(arg) => {
                if scroll_canvas_dir(state, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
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
                SemanticAction::Scroll(dir) => {
                    if scroll_canvas_dir(state, dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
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
        ID_STATUS_LEFT | ID_STATUS_RIGHT => SemanticOutcome::Unsupported,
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
