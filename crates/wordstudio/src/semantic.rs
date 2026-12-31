//! OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT`
//! dispatcher for WordStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, sanitize_utf8,
    verb_eq, CommandSpec, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED,
    ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE, VALUE_MAX,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::engine::{
    FocusTarget, Layout, PaperTheme, Ribbon1Btn, Ribbon2Btn, SidebarTab, WordStudioState,
    MAX_SIDEBAR_ROWS, PAPER_MARGIN_X, PAPER_OUTER_PAD_Y, PAPER_W,
};
use crate::model::{color_label, Align, DocBlock, ParaStyle, TEXT_COLORS};

// ===========================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved; 10..=109 unique)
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
pub const ID_SIDEBAR_SCROLL: u32 = 53;
pub const ID_OUTLINE_ITEM_BASE: u32 = 54; // 54..=65
pub const ID_FILE_ITEM_BASE: u32 = 70; // 70..=81

// Document, Active Block Editor, Scroll Slider, Status Bar (84..=91)
pub const ID_DOCUMENT: u32 = 84;
pub const ID_ACTIVE_EDITOR: u32 = 85;
pub const ID_SCROLL_SLIDER: u32 = 86;
pub const ID_STATUS_LEFT: u32 = 90;
pub const ID_STATUS_RIGHT: u32 = 91;

// Visible non-active viewport blocks (100..=109)
pub const ID_BLOCK_BASE: u32 = 100;
pub const MAX_SEMANTIC_BLOCKS: usize = 10;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "doc.new",
        args: "",
        summary: "Create a new blank document",
    },
    CommandSpec {
        verb: "doc.open",
        args: "<path>",
        summary: "Open .docx, .md, or .txt document",
    },
    CommandSpec {
        verb: "doc.title",
        args: "<title>",
        summary: "Set document title metadata",
    },
    CommandSpec {
        verb: "doc.header",
        args: "<text>",
        summary: "Set page layout header text",
    },
    CommandSpec {
        verb: "doc.footer",
        args: "<text>",
        summary: "Set page layout footer text",
    },
    CommandSpec {
        verb: "path",
        args: "<path>",
        summary: "Set active file path",
    },
    CommandSpec {
        verb: "save",
        args: "[path]",
        summary: "Save OOXML .docx document",
    },
    CommandSpec {
        verb: "export",
        args: "<docx|pdf|html|md>",
        summary: "Export document as DOCX, PDF, HTML, or MD",
    },
    CommandSpec {
        verb: "files.refresh",
        args: "",
        summary: "Refresh /home files list",
    },
    CommandSpec {
        verb: "sidebar",
        args: "<outline|files>",
        summary: "Switch Outline or Files sidebar tab",
    },
    CommandSpec {
        verb: "style",
        args: "<normal|h1|h2|h3|bullet|numbered|quote|code>",
        summary: "Apply paragraph or heading style",
    },
    CommandSpec {
        verb: "format.bold",
        args: "[on|off|toggle]",
        summary: "Set or toggle bold text formatting",
    },
    CommandSpec {
        verb: "format.italic",
        args: "[on|off|toggle]",
        summary: "Set or toggle italic text formatting",
    },
    CommandSpec {
        verb: "format.underline",
        args: "[on|off|toggle]",
        summary: "Set or toggle underline formatting",
    },
    CommandSpec {
        verb: "format.color",
        args: "<auto|blue|red|green|violet|amber|next>",
        summary: "Set or cycle text ink color",
    },
    CommandSpec {
        verb: "align",
        args: "<left|center|right|next>",
        summary: "Set or cycle paragraph alignment",
    },
    CommandSpec {
        verb: "block.select",
        args: "<idx>",
        summary: "Jump cursor to 0-based block index",
    },
    CommandSpec {
        verb: "block.set",
        args: "<text>",
        summary: "Replace active paragraph or table cell text",
    },
    CommandSpec {
        verb: "block.add",
        args: "[style=<S>] <text>",
        summary: "Insert styled paragraph after cursor",
    },
    CommandSpec {
        verb: "block.delete",
        args: "",
        summary: "Delete active document block",
    },
    CommandSpec {
        verb: "type",
        args: "<text>",
        summary: "Insert text at current cursor",
    },
    CommandSpec {
        verb: "table.insert",
        args: "[rows=<R> cols=<C>]",
        summary: "Insert bordered table after cursor",
    },
    CommandSpec {
        verb: "table.cell",
        args: "r=<R> c=<C> [text=<T>]",
        summary: "Select or edit active table cell",
    },
    CommandSpec {
        verb: "table.add_row",
        args: "",
        summary: "Append row to active table",
    },
    CommandSpec {
        verb: "table.add_col",
        args: "",
        summary: "Append column to active table",
    },
    CommandSpec {
        verb: "table.del_row",
        args: "",
        summary: "Delete active row from table",
    },
    CommandSpec {
        verb: "page.break",
        args: "",
        summary: "Insert explicit page break",
    },
    CommandSpec {
        verb: "outline.jump",
        args: "<idx|title>",
        summary: "Jump to heading by outline index or title",
    },
    CommandSpec {
        verb: "find",
        args: "<query>",
        summary: "Open Find bar and search document",
    },
    CommandSpec {
        verb: "find.next",
        args: "",
        summary: "Jump to next search match",
    },
    CommandSpec {
        verb: "replace",
        args: "find=<A> with=<B> [all]",
        summary: "Replace current or all matches",
    },
    CommandSpec {
        verb: "find.close",
        args: "",
        summary: "Close Find and Replace bar",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last document change",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone document change",
    },
    CommandSpec {
        verb: "theme",
        args: "<light|dark|toggle>",
        summary: "Switch Paper Light or Studio Dark theme",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom|+N|-N> [target=doc|sidebar]",
        summary: "Scroll document canvas or sidebar",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show WordStudio command summary",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh document, page, and log status",
    },
];

/// Side effects requested by `handle_semantic_act` for the OS event loop (or test harness).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub refresh_home: bool,
    pub save_docx: bool,
    pub export_pdf: bool,
    pub export_html: bool,
    pub export_md: bool,
    pub open_path: Option<String>,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for WordStudio Pro.
pub fn schema_json(state: &WordStudioState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("wordstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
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

fn push_toggle_btn(
    tree: &mut SemanticTree,
    id: u32,
    rect: Rect,
    label: &str,
    enabled: bool,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if enabled {
        st |= ST_ENABLED;
    }
    if selected {
        st |= ST_SELECTED;
    }
    tree.push(id, Role::Button, st, rect, label, "");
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

fn visible_other_blocks(state: &WordStudioState) -> Vec<(usize, Rect)> {
    let vp = Layout::viewport_rect(state.find_bar_open);
    let lay = state.layout();
    let paper_x = Layout::paper_left(state.find_bar_open);
    let content_x = paper_x + PAPER_MARGIN_X;
    let content_w = PAPER_W - PAPER_MARGIN_X * 2;
    let mut out = Vec::new();
    for bl in &lay.blocks {
        if out.len() >= MAX_SEMANTIC_BLOCKS {
            break;
        }
        if bl.block_idx == state.cursor.block {
            continue;
        }
        let top = vp.top + PAPER_OUTER_PAD_Y + bl.top - state.scroll_y;
        let rect = Rect::from_xywh(content_x, top, content_w, bl.height).intersect(vp);
        if rect.width() > 0 && rect.height() > 0 {
            out.push((bl.block_idx, rect));
        }
    }
    out
}

pub fn build_semantic_tree(state: &WordStudioState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar rect)
    tree.app_control(
        Layout::app_control_rect(),
        "WordStudio Pro Control",
        &document_summary(state),
    );

    // 1. Ribbon Row 1: File & Actions + Path Textbox
    tree.button(
        ID_BTN_NEW,
        Layout::ribbon1_btn(Ribbon1Btn::New),
        "New Document",
        true,
        false,
    );
    push_toggle_btn(
        &mut tree,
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
    push_toggle_btn(
        &mut tree,
        ID_BTN_FIND,
        Layout::ribbon1_btn(Ribbon1Btn::Find),
        "Find and Replace",
        true,
        state.find_bar_open,
    );
    push_toggle_btn(
        &mut tree,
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
    push_toggle_btn(
        &mut tree,
        ID_BTN_BOLD,
        Layout::ribbon2_btn(Ribbon2Btn::Bold),
        "Bold",
        in_para,
        state.typing_fmt.bold,
    );
    push_toggle_btn(
        &mut tree,
        ID_BTN_ITALIC,
        Layout::ribbon2_btn(Ribbon2Btn::Italic),
        "Italic",
        in_para,
        state.typing_fmt.italic,
    );
    push_toggle_btn(
        &mut tree,
        ID_BTN_UNDERLINE,
        Layout::ribbon2_btn(Ribbon2Btn::Underline),
        "Underline",
        in_para,
        state.typing_fmt.underline,
    );
    let col_lbl = format!("Text Color: {}", color_label(state.typing_fmt.color_xrgb));
    push_toggle_btn(
        &mut tree,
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
    push_toggle_btn(
        &mut tree,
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
        tree.button(
            ID_BTN_FIND_CLOSE,
            Layout::find_close_rect(),
            "Close Find Bar",
            true,
            false,
        );
    }

    // 4. Left Sidebar: Outline / Files tabs + ScrollArea + list entries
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

    let sb_list = Layout::sidebar_list_rect(state.sidebar_tab, state.find_bar_open);
    match state.sidebar_tab {
        SidebarTab::Outline => {
            let outline = state.outline();
            let sb_val = format!("{} headings (scroll {})", outline.len(), state.sidebar_scroll);
            tree.scrollarea(ID_SIDEBAR_SCROLL, sb_list, "Outline List", &sb_val);
            let vis = outline
                .len()
                .saturating_sub(state.sidebar_scroll)
                .min(MAX_SIDEBAR_ROWS);
            for slot in 0..vis {
                let item = &outline[state.sidebar_scroll + slot];
                let r = Layout::sidebar_row_rect(SidebarTab::Outline, state.find_bar_open, slot)
                    .intersect(sb_list);
                if r.width() > 0 && r.height() > 0 {
                    let lbl = format!("H{}: {}", item.level, item.title);
                    tree.list_item_in(
                        ID_OUTLINE_ITEM_BASE + slot as u32,
                        ID_SIDEBAR_SCROLL,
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
            let sb_val = format!(
                "{} files (scroll {})",
                state.home_files.len(),
                state.sidebar_scroll
            );
            tree.scrollarea(ID_SIDEBAR_SCROLL, sb_list, "Home Files List", &sb_val);
            let vis = state
                .home_files
                .len()
                .saturating_sub(state.sidebar_scroll)
                .min(MAX_SIDEBAR_ROWS);
            for slot in 0..vis {
                let f = &state.home_files[state.sidebar_scroll + slot];
                let r = Layout::sidebar_row_rect(SidebarTab::Files, state.find_bar_open, slot)
                    .intersect(sb_list);
                if r.width() > 0 && r.height() > 0 {
                    tree.list_item_in(
                        ID_FILE_ITEM_BASE + slot as u32,
                        ID_SIDEBAR_SCROLL,
                        r,
                        &f.name,
                        f.kind_badge,
                        state.file_path == f.path,
                    );
                }
            }
        }
    }

    // 5. Center Document (`Role::Document`), Scroll Slider (`Role::Slider`), Active Editor & Other Visible Blocks
    let vp = Layout::viewport_rect(state.find_bar_open);
    let summary = document_summary(state);
    let mut doc_st =
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_SCROLL | CAP_COMMAND;
    if state.focus == FocusTarget::Editor {
        doc_st |= ST_FOCUSED;
    }
    tree.push_child(
        ID_DOCUMENT,
        0,
        Role::Document,
        doc_st,
        vp,
        "WordStudio Document",
        &summary,
    );

    let max_s = state.max_scroll_y();
    let scroll_val = format!("{}px / {}px", state.scroll_y, max_s);
    tree.slider(
        ID_SCROLL_SLIDER,
        Layout::scrollbar_rect(state.find_bar_open),
        "Document Scroll Position",
        &scroll_val,
        true,
        false,
    );

    let lay = state.layout();
    let paper_x = Layout::paper_left(state.find_bar_open);
    let content_x = paper_x + PAPER_MARGIN_X;
    let content_w = PAPER_W - PAPER_MARGIN_X * 2;

    // Active block textbox inside ID_DOCUMENT; if active block is scrolled off-screen,
    // anchor in the non-overlapping left desk margin strip inside vp.
    let active_rect = lay
        .blocks
        .get(state.cursor.block)
        .map(|bl| {
            let top = vp.top + PAPER_OUTER_PAD_Y + bl.top - state.scroll_y;
            Rect::from_xywh(content_x, top, content_w, bl.height).intersect(vp)
        })
        .filter(|r| r.width() > 0 && r.height() > 0)
        .unwrap_or_else(|| {
            let margin_w = (paper_x - vp.left - 4).max(16);
            Rect::from_xywh(vp.left + 2, vp.top + 2, margin_w, 24)
        });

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
    let mut act_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | ST_SELECTED;
    if state.focus == FocusTarget::Editor {
        act_st |= ST_FOCUSED;
    }
    tree.push_child(
        ID_ACTIVE_EDITOR,
        ID_DOCUMENT,
        Role::Textbox,
        act_st,
        active_rect,
        &editor_label,
        &active_val,
    );

    // Expose up to 10 other visible blocks as non-overlapping children of ID_DOCUMENT
    for (slot, (bidx, rect)) in visible_other_blocks(state).into_iter().enumerate() {
        let (lbl, val) = match &state.doc.blocks[bidx] {
            DocBlock::Paragraph(p) => (
                format!("Block {} ({})", bidx + 1, p.style.short_label()),
                p.plain_text(),
            ),
            DocBlock::Table(t) => (
                format!("Block {} (Table {}x{})", bidx + 1, t.row_count(), t.col_count()),
                t.cell(0, 0).map(String::from).unwrap_or_default(),
            ),
            DocBlock::PageBreak => (
                format!("Block {} (Page Break)", bidx + 1),
                String::from("---"),
            ),
        };
        let st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE | CAP_SET_VALUE;
        tree.push_child(
            ID_BLOCK_BASE + slot as u32,
            ID_DOCUMENT,
            Role::ListItem,
            st,
            rect,
            &lbl,
            &val,
        );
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

fn parse_style(raw: &str) -> Option<ParaStyle> {
    let s = raw.trim();
    if verb_eq(s, "normal") || verb_eq(s, "body") || verb_eq(s, "p") {
        Some(ParaStyle::Normal)
    } else if verb_eq(s, "h1") || verb_eq(s, "heading1") {
        Some(ParaStyle::Heading1)
    } else if verb_eq(s, "h2") || verb_eq(s, "heading2") {
        Some(ParaStyle::Heading2)
    } else if verb_eq(s, "h3") || verb_eq(s, "heading3") {
        Some(ParaStyle::Heading3)
    } else if verb_eq(s, "bullet") || verb_eq(s, "ul") {
        Some(ParaStyle::Bullet)
    } else if verb_eq(s, "numbered") || verb_eq(s, "num") || verb_eq(s, "ol") {
        Some(ParaStyle::Numbered)
    } else if verb_eq(s, "quote") || verb_eq(s, "blockquote") {
        Some(ParaStyle::Quote)
    } else if verb_eq(s, "code") {
        Some(ParaStyle::Code)
    } else {
        None
    }
}

fn parse_color_arg(raw: &str) -> Option<Option<u32>> {
    let s = raw.trim();
    if verb_eq(s, "auto") || verb_eq(s, "default") || verb_eq(s, "none") {
        Some(TEXT_COLORS[0])
    } else if verb_eq(s, "blue") {
        Some(TEXT_COLORS[1])
    } else if verb_eq(s, "red") {
        Some(TEXT_COLORS[2])
    } else if verb_eq(s, "green") {
        Some(TEXT_COLORS[3])
    } else if verb_eq(s, "violet") || verb_eq(s, "purple") {
        Some(TEXT_COLORS[4])
    } else if verb_eq(s, "amber") || verb_eq(s, "orange") {
        Some(TEXT_COLORS[5])
    } else {
        None
    }
}

fn scroll_doc_dir(state: &mut WordStudioState, raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    let max_s = state.max_scroll_y();
    if verb_eq(s, "up") {
        state.scroll_paper(-60);
    } else if verb_eq(s, "down") {
        state.scroll_paper(60);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.page_move(true);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.page_move(false);
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        state.set_scroll_y(0);
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        state.set_scroll_y(max_s);
    } else {
        let clean = s.strip_suffix("px").unwrap_or(s).trim();
        let Some(next) = parse_adjust_delta(clean, state.scroll_y, 60, 0, max_s) else {
            return false;
        };
        state.set_scroll_y(next);
    }
    state.set_status(format!("Scroll {}px / {}px", state.scroll_y, max_s), false);
    true
}

fn scroll_sidebar_dir(state: &mut WordStudioState, raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    let total = match state.sidebar_tab {
        SidebarTab::Outline => state.outline().len(),
        SidebarTab::Files => state.home_files.len(),
    };
    let max_s = total.saturating_sub(1);
    if verb_eq(s, "up") {
        state.sidebar_scroll = state.sidebar_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        state.sidebar_scroll = (state.sidebar_scroll + 1).min(max_s);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.sidebar_scroll = state.sidebar_scroll.saturating_sub(MAX_SIDEBAR_ROWS);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.sidebar_scroll = (state.sidebar_scroll + MAX_SIDEBAR_ROWS).min(max_s);
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        state.sidebar_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        state.sidebar_scroll = max_s;
    } else if let Some(next) = parse_adjust_delta(s, state.sidebar_scroll as i32, 1, 0, max_s as i32) {
        state.sidebar_scroll = next.max(0) as usize;
    } else {
        return false;
    }
    true
}

/// Extract text payload for `block.add [style=<S>] <text>`.
fn strip_leading_style_kv(args: &str) -> &str {
    let t = args.trim();
    if t.len() >= 6 && t[..6].eq_ignore_ascii_case("style=") {
        let rest = &t[6..];
        match rest.find(char::is_whitespace) {
            Some(idx) => rest[idx..].trim_start(),
            None => "",
        }
    } else {
        t
    }
}

/// Execute a Semantic Control v3 command string on `NID_APP_CTL` (`id=1`).
pub fn handle_app_command(
    state: &mut WordStudioState,
    raw: &str,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "doc.new") {
        state.new_document();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.open") {
        let path = unquote_if_wrapped(args);
        if path.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        effects.open_path = Some(String::from(path));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.title") {
        let title = unquote_if_wrapped(args);
        if title.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.set_doc_title(title);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.header") {
        state.set_doc_header(unquote_if_wrapped(args));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.footer") {
        state.set_doc_footer(unquote_if_wrapped(args));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let path = unquote_if_wrapped(args);
        if path.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.set_file_path(path);
        state.set_status(format!("File path -> {}", state.file_path), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let path = unquote_if_wrapped(args);
        if !path.is_empty() {
            state.set_file_path(path);
        }
        effects.save_docx = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let fmt = args.trim();
        if verb_eq(fmt, "docx") {
            effects.save_docx = true;
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "pdf") {
            effects.export_pdf = true;
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "html") {
            effects.export_html = true;
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "md") || verb_eq(fmt, "markdown") {
            effects.export_md = true;
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "files.refresh") {
        state.sidebar_tab = SidebarTab::Files;
        state.sidebar_scroll = 0;
        effects.refresh_home = true;
        state.set_status("Refreshed /home document list", false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sidebar") {
        let tab = args.trim();
        if verb_eq(tab, "outline") {
            state.sidebar_tab = SidebarTab::Outline;
            state.sidebar_scroll = 0;
            return SemanticOutcome::Ok;
        }
        if verb_eq(tab, "files") {
            state.sidebar_tab = SidebarTab::Files;
            state.sidebar_scroll = 0;
            effects.refresh_home = true;
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "style") {
        let Some(st) = parse_style(args) else {
            return SemanticOutcome::Unsupported;
        };
        return if state.set_para_style(st) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "format.bold") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_bold();
        } else if verb_eq(a, "on") || verb_eq(a, "true") || a == "1" {
            state.set_bold(true);
        } else if verb_eq(a, "off") || verb_eq(a, "false") || a == "0" {
            state.set_bold(false);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "format.italic") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_italic();
        } else if verb_eq(a, "on") || verb_eq(a, "true") || a == "1" {
            state.set_italic(true);
        } else if verb_eq(a, "off") || verb_eq(a, "false") || a == "0" {
            state.set_italic(false);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "format.underline") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_underline();
        } else if verb_eq(a, "on") || verb_eq(a, "true") || a == "1" {
            state.set_underline(true);
        } else if verb_eq(a, "off") || verb_eq(a, "false") || a == "0" {
            state.set_underline(false);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "format.color") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            state.cycle_text_color();
            return SemanticOutcome::Ok;
        }
        let Some(col) = parse_color_arg(a) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_text_color(col);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "align") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            return if state.cycle_align() {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        let align = if verb_eq(a, "left") {
            Align::Left
        } else if verb_eq(a, "center") {
            Align::Center
        } else if verb_eq(a, "right") {
            Align::Right
        } else {
            return SemanticOutcome::Unsupported;
        };
        return if state.set_align(align) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "block.select") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= state.doc.blocks.len() {
            return SemanticOutcome::NotFound;
        }
        state.jump_to_block(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "block.set") {
        let text = unquote_if_wrapped(args);
        state.focus = FocusTarget::Editor;
        state.set_active_block_text(text);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "block.add") {
        let style = match parse_kv_arg(args, "style") {
            Some(s) => match parse_style(s) {
                Some(ps) => ps,
                None => return SemanticOutcome::Unsupported,
            },
            None => ParaStyle::Normal,
        };
        let text = unquote_if_wrapped(strip_leading_style_kv(args));
        return if state.append_paragraph(style, text) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "block.delete") {
        state.delete_active_block();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "type") {
        let text = unquote_if_wrapped(args);
        if text.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.focus = FocusTarget::Editor;
        let unescaped = text.replace("\\n", "\n");
        return if state.paste_text(&unescaped) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "table.insert") {
        let rows = match parse_kv_arg(args, "rows") {
            Some(v) => match v.parse::<usize>() {
                Ok(n) if n >= 1 => n,
                _ => return SemanticOutcome::Unsupported,
            },
            None => 3,
        };
        let cols = match parse_kv_arg(args, "cols") {
            Some(v) => match v.parse::<usize>() {
                Ok(n) if n >= 1 => n,
                _ => return SemanticOutcome::Unsupported,
            },
            None => 3,
        };
        return if state.insert_table(rows, cols) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "table.cell") {
        let Some(r_str) = parse_kv_arg(args, "r") else {
            return SemanticOutcome::Unsupported;
        };
        let Some(c_str) = parse_kv_arg(args, "c") else {
            return SemanticOutcome::Unsupported;
        };
        let (Ok(r), Ok(c)) = (r_str.parse::<usize>(), c_str.parse::<usize>()) else {
            return SemanticOutcome::Unsupported;
        };
        let text = parse_kv_arg(args, "text");
        return if state.select_table_cell(r, c, text) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        };
    }

    if verb_eq(verb, "table.add_row") {
        return if state.table_add_row() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "table.add_col") {
        return if state.table_add_col() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "table.del_row") {
        return if state.table_delete_row() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "page.break") {
        return if state.insert_page_break() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "outline.jump") {
        let q = unquote_if_wrapped(args);
        if q.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let outline = state.outline();
        if let Ok(idx) = q.parse::<usize>() {
            let Some(item) = outline.get(idx) else {
                return SemanticOutcome::NotFound;
            };
            state.jump_to_block(item.block_idx);
            state.set_status(format!("Jumped to {}", item.title), false);
            return SemanticOutcome::Ok;
        }
        let low = q.to_ascii_lowercase();
        if let Some(item) = outline
            .iter()
            .find(|o| o.title.to_ascii_lowercase().contains(&low))
        {
            state.jump_to_block(item.block_idx);
            state.set_status(format!("Jumped to {}", item.title), false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }

    if verb_eq(verb, "find") {
        let q = unquote_if_wrapped(args);
        state.open_find_bar(false);
        state.set_find_query(q);
        state.set_status(
            format!("Find '{}' — {} match(es)", state.find_query, state.find_matches.len()),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "find.next") {
        state.find_next();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "replace") {
        let find_q = parse_kv_arg(args, "find");
        let with_q = parse_kv_arg(args, "with");
        if find_q.is_none() && with_q.is_none() && args.trim().is_empty() {
            state.replace_current();
            return SemanticOutcome::Ok;
        }
        if let Some(fq) = find_q {
            state.open_find_bar(true);
            state.set_find_query(fq);
        }
        if let Some(wq) = with_q {
            state.set_replace_query(wq);
        }
        let do_all = args
            .split_whitespace()
            .any(|tok| verb_eq(tok, "all") || verb_eq(tok, "all=true"));
        if do_all {
            state.replace_all();
        } else {
            state.replace_current();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "find.close") {
        state.close_find_bar();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        state.undo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        state.redo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "theme") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_theme();
        } else if verb_eq(a, "light") || verb_eq(a, "paper") {
            state.set_theme(PaperTheme::PaperLight);
        } else if verb_eq(a, "dark") || verb_eq(a, "studio") {
            state.set_theme(PaperTheme::StudioDark);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        let target = parse_kv_arg(args, "target").unwrap_or("doc");
        let dir = args
            .split_whitespace()
            .find(|tok| !tok.contains('='))
            .unwrap_or("");
        let ok = if verb_eq(target, "sidebar") {
            scroll_sidebar_dir(state, dir)
        } else if verb_eq(target, "doc") || verb_eq(target, "document") || verb_eq(target, "paper") {
            scroll_doc_dir(state, dir)
        } else {
            false
        };
        return if ok {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().take(10).map(|c| c.verb).collect();
        state.set_status(
            format!("Commands ({}): {} ...", COMMANDS.len(), verbs.join(", ")),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let s = schema_json(state);
        state.set_status(
            format!("Schema v3: {} cmds, {} bytes (<= 8192)", COMMANDS.len(), s.len()),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let log_sum = state.sem_log.summary_text();
        let msg = if log_sum.is_empty() {
            format!(
                "{} | {}w {}p {}t | {}",
                state.doc.title,
                state.doc.word_count(),
                state.doc.page_count(),
                state.doc.table_count(),
                state.theme.label()
            )
        } else {
            format!(
                "{} | {}w {}p | {}",
                state.doc.title,
                state.doc.word_count(),
                state.doc.page_count(),
                log_sum
            )
        };
        state.set_status(msg, false);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly onto `WordStudioState`.
pub fn handle_semantic_act(
    state: &mut WordStudioState,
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
                state.toggle_theme();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if scroll_doc_dir(state, dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
        };
    }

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
        ID_SIDEBAR_SCROLL => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if scroll_sidebar_dir(state, dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        ID_DOCUMENT => match action {
            SemanticAction::Focus | SemanticAction::Select => {
                state.focus = FocusTarget::Editor;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.focus = FocusTarget::Editor;
                state.set_active_block_text(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if scroll_doc_dir(state, dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Command(cmd) => handle_app_command(state, cmd, effects),
            _ => SemanticOutcome::Unsupported,
        },
        ID_ACTIVE_EDITOR => match action {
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
        ID_SCROLL_SLIDER => match action {
            SemanticAction::Adjust(arg)
            | SemanticAction::SetValue(arg)
            | SemanticAction::Scroll(arg) => {
                if scroll_doc_dir(state, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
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
                SemanticAction::Scroll(dir) => {
                    if scroll_sidebar_dir(state, dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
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
                SemanticAction::Scroll(dir) => {
                    if scroll_sidebar_dir(state, dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (ID_BLOCK_BASE..ID_BLOCK_BASE + MAX_SEMANTIC_BLOCKS as u32).contains(&id) => {
            let slot = (id - ID_BLOCK_BASE) as usize;
            let others = visible_other_blocks(state);
            let Some(&(bidx, _)) = others.get(slot) else {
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
                SemanticAction::Scroll(dir) => {
                    if scroll_doc_dir(state, dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        ID_STATUS_LEFT | ID_STATUS_RIGHT => SemanticOutcome::Unsupported,
        ID_LBL_MATCHES if state.find_bar_open => SemanticOutcome::Unsupported,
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
