//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for WordStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{sanitize_utf8, SemanticAction, SemanticOutcome, SemanticTree, VALUE_MAX};
use gui_core::Rect;

use crate::engine::{
    FocusTarget, Layout, PaperTheme, Ribbon1Btn, Ribbon2Btn, SidebarTab, WordStudioState,
    MAX_SIDEBAR_ROWS, PAPER_MARGIN_X, PAPER_OUTER_PAD_Y, PAPER_W,
};
use crate::model::{color_label, DocBlock, ParaStyle};

// ===========================================================================
// Stable Semantic Node IDs
// ===========================================================================

// Ribbon Row 1 (10..=19)
pub const ID_BTN_NEW: u32 = 10;
pub const ID_BTN_OPEN_HOME: u32 = 11;
pub const ID_BTN_SAVE_DOCX: u32 = 12;
pub const ID_BTN_EXPORT_PDF: u32 = 13;
pub const ID_BTN_EXPORT_MD: u32 = 14;
pub const ID_BTN_UNDO: u32 = 15;
pub const ID_BTN_REDO: u32 = 16;
pub const ID_BTN_FIND: u32 = 17;
pub const ID_BTN_THEME: u32 = 18;
pub const ID_INPUT_PATH: u32 = 19;

// Ribbon Row 2 (20..=37)
pub const ID_BTN_STYLE_NORMAL: u32 = 20;
pub const ID_BTN_STYLE_H1: u32 = 21;
pub const ID_BTN_STYLE_H2: u32 = 22;
pub const ID_BTN_STYLE_H3: u32 = 23;
pub const ID_BTN_STYLE_QUOTE: u32 = 24;
pub const ID_BTN_STYLE_CODE: u32 = 25;
pub const ID_BTN_BOLD: u32 = 26;
pub const ID_BTN_ITALIC: u32 = 27;
pub const ID_BTN_UNDERLINE: u32 = 28;
pub const ID_BTN_COLOR: u32 = 29;
pub const ID_BTN_BULLET: u32 = 30;
pub const ID_BTN_NUMBERED: u32 = 31;
pub const ID_BTN_ALIGN: u32 = 32;
pub const ID_BTN_INSERT_TABLE: u32 = 33;
pub const ID_BTN_ADD_ROW: u32 = 34;
pub const ID_BTN_ADD_COL: u32 = 35;
pub const ID_BTN_DEL_ROW: u32 = 36;
pub const ID_BTN_PAGE_BREAK: u32 = 37;

// Collapsible Find & Replace Bar (40..=46)
pub const ID_INPUT_FIND: u32 = 40;
pub const ID_LBL_MATCHES: u32 = 41;
pub const ID_INPUT_REPLACE: u32 = 42;
pub const ID_BTN_FIND_NEXT: u32 = 43;
pub const ID_BTN_REPLACE: u32 = 44;
pub const ID_BTN_REPLACE_ALL: u32 = 45;
pub const ID_BTN_FIND_CLOSE: u32 = 46;

// Left Sidebar (50..=81)
pub const ID_TAB_OUTLINE: u32 = 50;
pub const ID_TAB_FILES: u32 = 51;
pub const ID_BTN_REFRESH_FILES: u32 = 52;
pub const ID_OUTLINE_ITEM_BASE: u32 = 54; // 54..=65
pub const ID_FILE_ITEM_BASE: u32 = 70; // 70..=81

// Document, Active Block Editor, Status Bar (84..=91)
pub const ID_DOCUMENT: u32 = 84;
pub const ID_ACTIVE_EDITOR: u32 = 85;
pub const ID_STATUS_LEFT: u32 = 90;
pub const ID_STATUS_RIGHT: u32 = 91;

// Visible viewport blocks (100..=109)
pub const ID_BLOCK_BASE: u32 = 100;
pub const MAX_SEMANTIC_BLOCKS: usize = 10;

/// Side effects requested by `handle_semantic_act` for the OS event loop (or test harness).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub refresh_home: bool,
    pub save_docx: bool,
    pub export_pdf: bool,
    pub export_md: bool,
    pub open_path: Option<String>,
}

fn document_summary(state: &WordStudioState) -> String {
    let preview = state
        .doc
        .blocks
        .iter()
        .find_map(|b| match b {
            DocBlock::Paragraph(p) => {
                let t = p.plain_text();
                let tr = t.trim();
                if tr.is_empty() {
                    None
                } else {
                    Some(String::from(tr))
                }
            }
            _ => None,
        })
        .unwrap_or_else(|| String::from("(Empty)"));
    let s = format!(
        "{} | {}w {}p {}t | {}",
        state.doc.title,
        state.doc.word_count(),
        state.doc.page_count(),
        state.doc.table_count(),
        preview
    );
    sanitize_utf8(&s, VALUE_MAX)
}

pub fn build_semantic_tree(state: &WordStudioState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Ribbon Row 1: File & Actions + Path Textbox
    tree.button(ID_BTN_NEW, Layout::ribbon1_btn(Ribbon1Btn::New), "New Document", true, false);
    tree.button(
        ID_BTN_OPEN_HOME,
        Layout::ribbon1_btn(Ribbon1Btn::OpenHome),
        "Open /home Files",
        true,
        state.sidebar_tab == SidebarTab::Files,
    );
    tree.button(
        ID_BTN_SAVE_DOCX,
        Layout::ribbon1_btn(Ribbon1Btn::SaveDocx),
        "Save DOCX",
        true,
        false,
    );
    tree.button(
        ID_BTN_EXPORT_PDF,
        Layout::ribbon1_btn(Ribbon1Btn::ExportPdf),
        "Export PDF",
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
        ID_BTN_FIND,
        Layout::ribbon1_btn(Ribbon1Btn::Find),
        "Find and Replace",
        true,
        state.find_bar_open,
    );
    tree.button(
        ID_BTN_THEME,
        Layout::ribbon1_btn(Ribbon1Btn::Theme),
        match state.theme {
            PaperTheme::PaperLight => "Theme: Paper Light",
            PaperTheme::StudioDark => "Theme: Studio Dark",
        },
        true,
        state.theme == PaperTheme::StudioDark,
    );
    tree.textbox(
        ID_INPUT_PATH,
        Layout::path_input_rect(),
        "File Path",
        &state.file_path,
        state.focus == FocusTarget::PathInput,
    );

    // 2. Ribbon Row 2: Styles, Inline Format, Lists, Alignment, Tables, PageBreak
    let active_style = state.active_style();
    let in_para = active_style.is_some();
    let in_table = matches!(state.active_block(), DocBlock::Table(_));

    tree.button(
        ID_BTN_STYLE_NORMAL,
        Layout::ribbon2_btn(Ribbon2Btn::Normal),
        "Style Normal",
        in_para,
        active_style == Some(ParaStyle::Normal),
    );
    tree.button(
        ID_BTN_STYLE_H1,
        Layout::ribbon2_btn(Ribbon2Btn::H1),
        "Style Heading 1",
        in_para,
        active_style == Some(ParaStyle::Heading1),
    );
    tree.button(
        ID_BTN_STYLE_H2,
        Layout::ribbon2_btn(Ribbon2Btn::H2),
        "Style Heading 2",
        in_para,
        active_style == Some(ParaStyle::Heading2),
    );
    tree.button(
        ID_BTN_STYLE_H3,
        Layout::ribbon2_btn(Ribbon2Btn::H3),
        "Style Heading 3",
        in_para,
        active_style == Some(ParaStyle::Heading3),
    );
    tree.button(
        ID_BTN_STYLE_QUOTE,
        Layout::ribbon2_btn(Ribbon2Btn::Quote),
        "Style Quote",
        in_para,
        active_style == Some(ParaStyle::Quote),
    );
    tree.button(
        ID_BTN_STYLE_CODE,
        Layout::ribbon2_btn(Ribbon2Btn::Code),
        "Style Code",
        in_para,
        active_style == Some(ParaStyle::Code),
    );
    tree.button(
        ID_BTN_BOLD,
        Layout::ribbon2_btn(Ribbon2Btn::Bold),
        "Bold",
        in_para,
        state.typing_fmt.bold,
    );
    tree.button(
        ID_BTN_ITALIC,
        Layout::ribbon2_btn(Ribbon2Btn::Italic),
        "Italic",
        in_para,
        state.typing_fmt.italic,
    );
    tree.button(
        ID_BTN_UNDERLINE,
        Layout::ribbon2_btn(Ribbon2Btn::Underline),
        "Underline",
        in_para,
        state.typing_fmt.underline,
    );
    let col_lbl = format!("Text Color: {}", color_label(state.typing_fmt.color_xrgb));
    tree.button(
        ID_BTN_COLOR,
        Layout::ribbon2_btn(Ribbon2Btn::Color),
        &col_lbl,
        in_para,
        state.typing_fmt.color_xrgb.is_some(),
    );
    tree.button(
        ID_BTN_BULLET,
        Layout::ribbon2_btn(Ribbon2Btn::Bullet),
        "Bullet List",
        in_para,
        active_style == Some(ParaStyle::Bullet),
    );
    tree.button(
        ID_BTN_NUMBERED,
        Layout::ribbon2_btn(Ribbon2Btn::Numbered),
        "Numbered List",
        in_para,
        active_style == Some(ParaStyle::Numbered),
    );
    let align_lbl = format!("Align: {}", state.active_align().short_label());
    tree.button(
        ID_BTN_ALIGN,
        Layout::ribbon2_btn(Ribbon2Btn::Align),
        &align_lbl,
        in_para,
        false,
    );
    tree.button(
        ID_BTN_INSERT_TABLE,
        Layout::ribbon2_btn(Ribbon2Btn::InsertTable),
        "Insert Table",
        true,
        false,
    );
    tree.button(
        ID_BTN_ADD_ROW,
        Layout::ribbon2_btn(Ribbon2Btn::AddRow),
        "Add Table Row",
        in_table,
        false,
    );
    tree.button(
        ID_BTN_ADD_COL,
        Layout::ribbon2_btn(Ribbon2Btn::AddCol),
        "Add Table Column",
        in_table,
        false,
    );
    tree.button(
        ID_BTN_DEL_ROW,
        Layout::ribbon2_btn(Ribbon2Btn::DelRow),
        "Delete Table Row",
        in_table,
        false,
    );
    tree.button(
        ID_BTN_PAGE_BREAK,
        Layout::ribbon2_btn(Ribbon2Btn::PageBreak),
        "Insert Page Break",
        true,
        false,
    );

    // 3. Collapsible Find & Replace Bar
    if state.find_bar_open {
        tree.textbox(
            ID_INPUT_FIND,
            Layout::find_input_rect(),
            "Find Text",
            &state.find_query,
            state.focus == FocusTarget::FindInput,
        );
        let m_txt = if state.find_query.is_empty() {
            String::from("0 matches")
        } else {
            format!("{} match(es)", state.find_matches.len())
        };
        tree.label(ID_LBL_MATCHES, Layout::find_matches_rect(), &m_txt);
        tree.textbox(
            ID_INPUT_REPLACE,
            Layout::replace_input_rect(),
            "Replace Text",
            &state.replace_query,
            state.focus == FocusTarget::ReplaceInput,
        );
        tree.button(
            ID_BTN_FIND_NEXT,
            Layout::find_next_rect(),
            "Find Next",
            !state.find_matches.is_empty(),
            false,
        );
        tree.button(
            ID_BTN_REPLACE,
            Layout::replace_one_rect(),
            "Replace",
            !state.find_matches.is_empty(),
            false,
        );
        tree.button(
            ID_BTN_REPLACE_ALL,
            Layout::replace_all_rect(),
            "Replace All",
            !state.find_matches.is_empty(),
            false,
        );
        tree.button(ID_BTN_FIND_CLOSE, Layout::find_close_rect(), "Close Find Bar", true, false);
    }

    // 4. Left Sidebar: Outline / Files tabs + list entries
    tree.tab(
        ID_TAB_OUTLINE,
        Layout::sidebar_tab_rect(SidebarTab::Outline, state.find_bar_open),
        "Outline",
        state.sidebar_tab == SidebarTab::Outline,
        false,
    );
    tree.tab(
        ID_TAB_FILES,
        Layout::sidebar_tab_rect(SidebarTab::Files, state.find_bar_open),
        "Files",
        state.sidebar_tab == SidebarTab::Files,
        false,
    );

    let sb = Layout::sidebar_rect(state.find_bar_open);
    match state.sidebar_tab {
        SidebarTab::Outline => {
            let outline = state.outline();
            let vis = outline.len().saturating_sub(state.sidebar_scroll).min(MAX_SIDEBAR_ROWS);
            for slot in 0..vis {
                let item = &outline[state.sidebar_scroll + slot];
                let r = Layout::sidebar_row_rect(SidebarTab::Outline, state.find_bar_open, slot)
                    .intersect(sb);
                if r.width() > 0 && r.height() > 0 {
                    let lbl = format!("H{}: {}", item.level, item.title);
                    tree.list_item(
                        ID_OUTLINE_ITEM_BASE + slot as u32,
                        r,
                        &lbl,
                        "",
                        state.cursor.block == item.block_idx,
                    );
                }
            }
        }
        SidebarTab::Files => {
            tree.button(
                ID_BTN_REFRESH_FILES,
                Layout::sidebar_refresh_rect(state.find_bar_open),
                "Refresh /home Files",
                true,
                false,
            );
            let vis = state
                .home_files
                .len()
                .saturating_sub(state.sidebar_scroll)
                .min(MAX_SIDEBAR_ROWS);
            for slot in 0..vis {
                let f = &state.home_files[state.sidebar_scroll + slot];
                let r = Layout::sidebar_row_rect(SidebarTab::Files, state.find_bar_open, slot)
                    .intersect(sb);
                if r.width() > 0 && r.height() > 0 {
                    tree.list_item(
                        ID_FILE_ITEM_BASE + slot as u32,
                        r,
                        &f.name,
                        f.kind_badge,
                        state.file_path == f.path,
                    );
                }
            }
        }
    }

    // 5. Center Document, Active Paragraph/Cell Editor, and Visible Blocks
    let vp = Layout::viewport_rect(state.find_bar_open);
    let summary = document_summary(state);
    tree.document(
        ID_DOCUMENT,
        vp,
        "WordStudio Document",
        &summary,
        state.focus == FocusTarget::Editor,
    );

    let lay = state.layout();
    let paper_x = Layout::paper_left(state.find_bar_open);
    let content_x = paper_x + PAPER_MARGIN_X;
    let content_w = PAPER_W - PAPER_MARGIN_X * 2;

    let active_rect = lay
        .blocks
        .get(state.cursor.block)
        .map(|bl| {
            let top = vp.top + PAPER_OUTER_PAD_Y + bl.top - state.scroll_y;
            Rect::from_xywh(content_x, top, content_w, bl.height).intersect(vp)
        })
        .filter(|r| r.width() > 0 && r.height() > 0)
        .unwrap_or_else(|| Rect::from_xywh(vp.left + 8, vp.top + 8, vp.width() - 16, 28));

    let editor_label = match state.active_block() {
        DocBlock::Paragraph(p) => format!("Active {} Block", p.style.short_label()),
        DocBlock::Table(_) => format!(
            "Table Cell R{}C{}",
            state.cursor.cell_row + 1,
            state.cursor.cell_col + 1
        ),
        DocBlock::PageBreak => String::from("Page Break"),
    };
    let active_val = state.active_text();
    tree.textbox(
        ID_ACTIVE_EDITOR,
        active_rect,
        &editor_label,
        &active_val,
        state.focus == FocusTarget::Editor,
    );

    // Expose up to 10 visible blocks for direct semantic selection/editing
    let mut emitted_blocks = 0usize;
    for bl in &lay.blocks {
        if emitted_blocks >= MAX_SEMANTIC_BLOCKS {
            break;
        }
        let top = vp.top + PAPER_OUTER_PAD_Y + bl.top - state.scroll_y;
        let rect = Rect::from_xywh(content_x, top, content_w, bl.height).intersect(vp);
        if rect.width() <= 0 || rect.height() <= 0 {
            continue;
        }
        let (lbl, val) = match &state.doc.blocks[bl.block_idx] {
            DocBlock::Paragraph(p) => (
                format!("Block {} ({})", bl.block_idx + 1, p.style.short_label()),
                p.plain_text(),
            ),
            DocBlock::Table(t) => (
                format!("Block {} (Table {}x{})", bl.block_idx + 1, t.row_count(), t.col_count()),
                t.cell(0, 0).map(String::from).unwrap_or_default(),
            ),
            DocBlock::PageBreak => (
                format!("Block {} (Page Break)", bl.block_idx + 1),
                String::from("---"),
            ),
        };
        tree.list_item(
            ID_BLOCK_BASE + emitted_blocks as u32,
            rect,
            &lbl,
            &val,
            state.cursor.block == bl.block_idx,
        );
        emitted_blocks += 1;
    }

    // 6. Bottom Status Bar
    let dirty_lbl = if state.dirty { "Modified" } else { "Saved" };
    let status_left = format!("{} | {}", dirty_lbl, state.status_msg);
    tree.label(ID_STATUS_LEFT, Layout::status_left_rect(), &status_left);

    let style_name = match state.active_block() {
        DocBlock::Paragraph(p) => p.style.short_label(),
        DocBlock::Table(_) => "Table",
        DocBlock::PageBreak => "Break",
    };
    let status_right = format!(
        "Page {}/{} | {} words | {} chars | {} paras | Style: {} | {}",
        state.doc.page_of_block(state.cursor.block),
        state.doc.page_count(),
        state.doc.word_count(),
        state.doc.char_count(),
        state.doc.paragraph_count(),
        style_name,
        state.theme.label()
    );
    tree.label(ID_STATUS_RIGHT, Layout::status_right_rect(), &status_right);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly onto `WordStudioState`.
pub fn handle_semantic_act(
    state: &mut WordStudioState,
    node_id: u32,
    action: SemanticAction<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    match node_id {
        ID_BTN_NEW => match action {
            SemanticAction::Invoke => {
                state.new_document();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_OPEN_HOME => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                if state.sidebar_tab == SidebarTab::Files {
                    state.sidebar_scroll = 0;
                    state.set_status(String::from("Refreshed /home document list"), false);
                } else {
                    state.sidebar_tab = SidebarTab::Files;
                    state.sidebar_scroll = 0;
                    state.set_status(String::from("Opened /home Files browser"), false);
                }
                effects.refresh_home = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_SAVE_DOCX => match action {
            SemanticAction::Invoke => {
                effects.save_docx = true;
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
        ID_BTN_EXPORT_MD => match action {
            SemanticAction::Invoke => {
                effects.export_md = true;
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
        ID_BTN_FIND => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_find_bar();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_THEME => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_theme();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_PATH => match action {
            SemanticAction::Focus => {
                state.focus = FocusTarget::PathInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                state.set_file_path(val);
                state.focus = FocusTarget::PathInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_STYLE_NORMAL => apply_style_act(state, ParaStyle::Normal, action),
        ID_BTN_STYLE_H1 => apply_style_act(state, ParaStyle::Heading1, action),
        ID_BTN_STYLE_H2 => apply_style_act(state, ParaStyle::Heading2, action),
        ID_BTN_STYLE_H3 => apply_style_act(state, ParaStyle::Heading3, action),
        ID_BTN_STYLE_QUOTE => apply_style_act(state, ParaStyle::Quote, action),
        ID_BTN_STYLE_CODE => apply_style_act(state, ParaStyle::Code, action),
        ID_BTN_BULLET => apply_style_act(state, ParaStyle::Bullet, action),
        ID_BTN_NUMBERED => apply_style_act(state, ParaStyle::Numbered, action),
        ID_BTN_BOLD => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_bold();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_ITALIC => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_italic();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_UNDERLINE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_underline();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_COLOR => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.cycle_text_color();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_ALIGN => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.cycle_align();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_INSERT_TABLE => match action {
            SemanticAction::Invoke => {
                state.insert_table(3, 3);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_ADD_ROW => match action {
            SemanticAction::Invoke => {
                state.table_add_row();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_ADD_COL => match action {
            SemanticAction::Invoke => {
                state.table_add_col();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_DEL_ROW => match action {
            SemanticAction::Invoke => {
                state.table_delete_row();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_PAGE_BREAK => match action {
            SemanticAction::Invoke => {
                state.insert_page_break();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_FIND if state.find_bar_open => match action {
            SemanticAction::Focus => {
                state.focus = FocusTarget::FindInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_find_query(v);
                state.focus = FocusTarget::FindInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_REPLACE if state.find_bar_open => match action {
            SemanticAction::Focus => {
                state.focus = FocusTarget::ReplaceInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_replace_query(v);
                state.focus = FocusTarget::ReplaceInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_FIND_NEXT if state.find_bar_open => match action {
            SemanticAction::Invoke => {
                state.find_next();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_REPLACE if state.find_bar_open => match action {
            SemanticAction::Invoke => {
                state.replace_current();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_REPLACE_ALL if state.find_bar_open => match action {
            SemanticAction::Invoke => {
                state.replace_all();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_FIND_CLOSE if state.find_bar_open => match action {
            SemanticAction::Invoke => {
                state.close_find_bar();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_TAB_OUTLINE => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.sidebar_tab = SidebarTab::Outline;
                state.sidebar_scroll = 0;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_TAB_FILES => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.sidebar_tab = SidebarTab::Files;
                state.sidebar_scroll = 0;
                effects.refresh_home = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_REFRESH_FILES if state.sidebar_tab == SidebarTab::Files => match action {
            SemanticAction::Invoke => {
                state.set_status(String::from("Refreshed /home document list"), false);
                effects.refresh_home = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_DOCUMENT | ID_ACTIVE_EDITOR => match action {
            SemanticAction::Focus | SemanticAction::Select => {
                state.focus = FocusTarget::Editor;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.focus = FocusTarget::Editor;
                state.set_active_block_text(v);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_OUTLINE_ITEM_BASE..ID_OUTLINE_ITEM_BASE + MAX_SIDEBAR_ROWS as u32).contains(&id)
            && state.sidebar_tab == SidebarTab::Outline =>
        {
            let slot = (id - ID_OUTLINE_ITEM_BASE) as usize;
            let outline = state.outline();
            let Some(item) = outline.get(state.sidebar_scroll + slot) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.jump_to_block(item.block_idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (ID_FILE_ITEM_BASE..ID_FILE_ITEM_BASE + MAX_SIDEBAR_ROWS as u32).contains(&id)
            && state.sidebar_tab == SidebarTab::Files =>
        {
            let slot = (id - ID_FILE_ITEM_BASE) as usize;
            let Some(entry) = state.home_files.get(state.sidebar_scroll + slot) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke => {
                    effects.open_path = Some(entry.path.clone());
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (ID_BLOCK_BASE..ID_BLOCK_BASE + MAX_SEMANTIC_BLOCKS as u32).contains(&id) => {
            let slot = (id - ID_BLOCK_BASE) as usize;
            let vp = Layout::viewport_rect(state.find_bar_open);
            let lay = state.layout();
            let paper_x = Layout::paper_left(state.find_bar_open);
            let content_x = paper_x + PAPER_MARGIN_X;
            let content_w = PAPER_W - PAPER_MARGIN_X * 2;
            let mut found_idx = None;
            let mut seen = 0usize;
            for bl in &lay.blocks {
                let top = vp.top + PAPER_OUTER_PAD_Y + bl.top - state.scroll_y;
                let rect = Rect::from_xywh(content_x, top, content_w, bl.height).intersect(vp);
                if rect.width() <= 0 || rect.height() <= 0 {
                    continue;
                }
                if seen == slot {
                    found_idx = Some(bl.block_idx);
                    break;
                }
                seen += 1;
            }
            let Some(bidx) = found_idx else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.jump_to_block(bidx);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(val) => {
                    state.jump_to_block(bidx);
                    state.set_active_block_text(val);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}

fn apply_style_act(
    state: &mut WordStudioState,
    style: ParaStyle,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
            state.set_para_style(style);
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}
