//! OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command dispatcher,
//! declarative JSON schema, and direct `OP_SEMANTIC_ACT` router for DualPane Commander.
//!
//! Pure `no_std + alloc` (zero float) so all semantic invariants and direct action handlers
//! are verified on both host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_INVOKE,
    CAP_SCROLL, CAP_SELECT, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::{
    engine::{
        file_name, format_size, is_protected_path, is_valid_name, join_path, normalize_path,
        now_ms, pane_summary_text, parent_path, plural, truncate_right, CommanderEngine,
        CopyStats, FsBackend, ModalState, PreviewMode, SortDir, StatusKind, APPS_DIR, HOME_DIR,
        WORKSPACE_DIR, WORKSPACE_DOCS_DIR,
    },
    layout::{
        app_control_rect, dialog_modal_layout, editor_modal_layout, viewer_modal_layout,
        AppLayout, PaneSide, SortColumn,
    },
};

// ============================================================================
// Stable Semantic Node ID Constants (NID_APP_CTL = 1 is reserved)
// ============================================================================

// Navigation bookmarks & pane tabs (10..29)
pub const NODE_TAB_HOME: u32 = 10;
pub const NODE_TAB_WORK: u32 = 11;
pub const NODE_TAB_DOCS: u32 = 12;
pub const NODE_TAB_APPS: u32 = 13;
pub const NODE_PANE_LEFT: u32 = 14;
pub const NODE_PANE_RIGHT: u32 = 15;

// Toolbar inputs, actions & toggles (30..59)
pub const NODE_FILTER_BOX: u32 = 30;
pub const NODE_FILTER_CLEAR: u32 = 31;
pub const NODE_BTN_SWAP: u32 = 32;
pub const NODE_BTN_SYNC: u32 = 33;
pub const NODE_CHK_HIDDEN: u32 = 34;
pub const NODE_CHK_PREVIEW: u32 = 35;
pub const NODE_BTN_REFRESH: u32 = 36;

pub const NODE_LEFT_UP: u32 = 40;
pub const NODE_LEFT_SYNC: u32 = 41;
pub const NODE_LEFT_SORT_NAME: u32 = 42;
pub const NODE_LEFT_SORT_EXT: u32 = 43;
pub const NODE_LEFT_SORT_SIZE: u32 = 44;

pub const NODE_RIGHT_UP: u32 = 45;
pub const NODE_RIGHT_SYNC: u32 = 46;
pub const NODE_RIGHT_SORT_NAME: u32 = 47;
pub const NODE_RIGHT_SORT_EXT: u32 = 48;
pub const NODE_RIGHT_SORT_SIZE: u32 = 49;

pub const NODE_FKEY_VIEW: u32 = 52;
pub const NODE_FKEY_EDIT: u32 = 53;
pub const NODE_FKEY_COPY: u32 = 54;
pub const NODE_FKEY_MOVE: u32 = 55;
pub const NODE_FKEY_RENAME: u32 = 56;
pub const NODE_FKEY_MKDIR: u32 = 57;
pub const NODE_FKEY_DELETE: u32 = 58;

// Quick Preview controls & readouts (60..79)
pub const NODE_PREVIEW_INSPECT: u32 = 60;
pub const NODE_PREVIEW_COPY_PATH: u32 = 61;
pub const NODE_PREVIEW_TEXT_MODE: u32 = 62;
pub const NODE_PREVIEW_HEX_MODE: u32 = 63;
pub const NODE_PREVIEW_ITEM_META: u32 = 64;
pub const NODE_PREVIEW_ITEM_PATH: u32 = 65;
pub const NODE_PREVIEW_CONTENT: u32 = 66;

// Visible file list items (80..119)
pub const NODE_LEFT_ROW_BASE: u32 = 80;
pub const NODE_LEFT_ROW_END: u32 = 99;
pub const NODE_RIGHT_ROW_BASE: u32 = 100;
pub const NODE_RIGHT_ROW_END: u32 = 119;

// Status, summary readouts, and pane scroll containers (120..139)
pub const NODE_STATUS: u32 = 120;
pub const NODE_LEFT_SUMMARY: u32 = 121;
pub const NODE_RIGHT_SUMMARY: u32 = 122;
pub const NODE_LEFT_LIST: u32 = 123;
pub const NODE_RIGHT_LIST: u32 = 124;

// Modal overlays (200..239)
pub const NODE_VIEWER_HEADER: u32 = 200;
pub const NODE_VIEWER_TEXT: u32 = 201;
pub const NODE_VIEWER_HEX: u32 = 202;
pub const NODE_VIEWER_COPY: u32 = 203;
pub const NODE_VIEWER_CLOSE: u32 = 204;
pub const NODE_VIEWER_BODY: u32 = 205;
pub const NODE_VIEWER_INFO: u32 = 206;

pub const NODE_EDITOR_HEADER: u32 = 210;
pub const NODE_EDITOR_BODY: u32 = 211;
pub const NODE_EDITOR_SAVE: u32 = 212;
pub const NODE_EDITOR_CANCEL: u32 = 213;
pub const NODE_EDITOR_STATUS: u32 = 214;

pub const NODE_DIALOG_HEADER: u32 = 220;
pub const NODE_DIALOG_PROMPT: u32 = 221;
pub const NODE_DIALOG_INPUT: u32 = 222;
pub const NODE_DIALOG_OK: u32 = 223;
pub const NODE_DIALOG_CANCEL: u32 = 224;
pub const NODE_DIALOG_ERROR: u32 = 225;

pub const NODE_DELETE_HEADER: u32 = 230;
pub const NODE_DELETE_SUMMARY: u32 = 231;
pub const NODE_DELETE_OK: u32 = 232;
pub const NODE_DELETE_CANCEL: u32 = 233;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL`.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "pane",
        args: "<left|right|toggle>",
        summary: "Switch active file pane",
    },
    CommandSpec {
        verb: "cd",
        args: "<PATH|home|work|docs|apps|..> [pane=left|right]",
        summary: "Navigate pane to directory",
    },
    CommandSpec {
        verb: "select",
        args: "<NAME|INDEX|first|last|up|down>",
        summary: "Select file or folder in active pane",
    },
    CommandSpec {
        verb: "open",
        args: "[NAME]",
        summary: "Enter directory or open selected file in F3 viewer",
    },
    CommandSpec {
        verb: "mark",
        args: "<NAME|toggle|all|clear>",
        summary: "Mark or unmark entries for batch operations",
    },
    CommandSpec {
        verb: "filter",
        args: "<TEXT|clear>",
        summary: "Filter active pane entries by substring",
    },
    CommandSpec {
        verb: "swap",
        args: "",
        summary: "Swap Left and Right panes",
    },
    CommandSpec {
        verb: "sync",
        args: "[left|right]",
        summary: "Sync opposite pane to active or named pane",
    },
    CommandSpec {
        verb: "sort",
        args: "<name|ext|size> [asc|desc] [pane=left|right]",
        summary: "Sort pane by column and direction",
    },
    CommandSpec {
        verb: "hidden",
        args: "[on|off|toggle]",
        summary: "Show or hide dotfiles",
    },
    CommandSpec {
        verb: "preview",
        args: "<on|off|toggle|text|hex>",
        summary: "Control Quick Preview drawer and Text/Hex mode",
    },
    CommandSpec {
        verb: "refresh",
        args: "",
        summary: "Reload both panes from filesystem",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom> [pane=left|right]",
        summary: "Scroll active or specified pane list",
    },
    CommandSpec {
        verb: "view",
        args: "[NAME]",
        summary: "Open F3 Text/Hex file viewer modal",
    },
    CommandSpec {
        verb: "edit",
        args: "[NAME]",
        summary: "Open F4 quick text editor modal",
    },
    CommandSpec {
        verb: "write",
        args: "<PATH> content=<TEXT>",
        summary: "Write text file directly and refresh panes",
    },
    CommandSpec {
        verb: "copy",
        args: "[src=<PATH>] [dst=<PATH>]",
        summary: "Copy marked/selected or named entry to destination",
    },
    CommandSpec {
        verb: "move",
        args: "[src=<PATH>] [dst=<PATH>]",
        summary: "Move marked/selected or named entry to destination",
    },
    CommandSpec {
        verb: "rename",
        args: "<NEW_NAME> [src=<PATH>]",
        summary: "Rename selected or named entry",
    },
    CommandSpec {
        verb: "mkdir",
        args: "<NAME>",
        summary: "Create new directory in active pane",
    },
    CommandSpec {
        verb: "delete",
        args: "[PATH]",
        summary: "Safely delete selected/named entry (root-protected)",
    },
    CommandSpec {
        verb: "modal",
        args: "<ok|cancel|save|close>",
        summary: "Confirm, save, or cancel active modal dialog",
    },
    CommandSpec {
        verb: "copy_path",
        args: "",
        summary: "Copy selected item path to clipboard",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 JSON schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full dual-pane commander status summary",
    },
];

/// Side effects requested by `handle_semantic_act` for the bare-metal event loop to execute.
#[derive(Debug, Default)]
pub struct SemanticSideEffects {
    pub persist: bool,
    pub copy_clipboard: Option<(String, &'static str)>,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for DualPane Commander.
pub fn schema_json(engine: &CommanderEngine, layout: &AppLayout) -> String {
    let tree = build_semantic_tree(engine, layout);
    format_schema_json("dualpane", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

fn push_app_control(tree: &mut SemanticTree, engine: &CommanderEngine) {
    let side_lbl = if engine.active == PaneSide::Left { "L" } else { "R" };
    let modal_lbl = match &engine.modal {
        ModalState::None => "main",
        ModalState::Viewer { .. } => "viewer",
        ModalState::Editor { .. } => "editor",
        ModalState::Input { .. } => "dialog",
        ModalState::ConfirmDelete { .. } => "confirm_delete",
    };
    let summary = format!(
        "{}:{} | L:{} R:{} | {} | {}",
        side_lbl,
        engine.active_pane().cwd,
        engine.left.entries.len(),
        engine.right.entries.len(),
        modal_lbl,
        engine.status
    );
    tree.app_control(app_control_rect(), "DualPane Control", &summary);
}

/// Build a deterministic, bounded OS-native Semantic Control v3 tree matching the exact painted layout.
pub fn build_semantic_tree(engine: &CommanderEngine, layout: &AppLayout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Always expose root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command)
    push_app_control(&mut tree, engine);

    match &engine.modal {
        ModalState::Viewer {
            path,
            title,
            text_lines,
            hex_lines,
            mode,
            scroll,
            size,
            ..
        } => {
            let vl = viewer_modal_layout();
            let header_rect = Rect::new(
                vl.header.left + 8,
                vl.header.top + 2,
                vl.btn_text.left - 6,
                vl.header.bottom - 2,
            );
            tree.push(
                NODE_VIEWER_HEADER,
                Role::Dialog,
                ST_VISIBLE,
                header_rect,
                &format!("F3 Viewer: {title}"),
                path,
            );
            tree.tab(
                NODE_VIEWER_TEXT,
                vl.btn_text,
                "Viewer Text Mode",
                *mode == PreviewMode::Text,
                false,
            );
            tree.tab(
                NODE_VIEWER_HEX,
                vl.btn_hex,
                "Viewer Hex Mode",
                *mode == PreviewMode::Hex,
                false,
            );
            tree.button(NODE_VIEWER_COPY, vl.btn_copy, "Copy File Preview", true, false);
            tree.button(NODE_VIEWER_CLOSE, vl.btn_close, "Close Viewer", true, false);

            let lines = match mode {
                PreviewMode::Text => text_lines,
                PreviewMode::Hex => hex_lines,
            };
            let snippet = compact_lines(lines, *scroll, 3);
            tree.document(
                NODE_VIEWER_BODY,
                vl.body,
                &format!("Viewer Content ({title})"),
                &snippet,
                true,
            );
            let info = format!(
                "{} | Line {}/{}",
                format_size(*size),
                (*scroll + 1).min(lines.len().max(1)),
                lines.len().max(1)
            );
            tree.label_val(NODE_VIEWER_INFO, vl.footer, "Viewer Info", &info);
            tree.label_val(NODE_STATUS, layout.status_bar, "Status", &engine.status);
            return tree;
        }
        ModalState::Editor {
            path,
            title,
            lines,
            cursor_row,
            cursor_col,
            scroll,
            dirty,
        } => {
            let el = editor_modal_layout();
            let hdr_label = if *dirty {
                format!("F4 Editor: {title} (unsaved)")
            } else {
                format!("F4 Editor: {title}")
            };
            tree.push(
                NODE_EDITOR_HEADER,
                Role::Dialog,
                ST_VISIBLE,
                el.header,
                &hdr_label,
                path,
            );
            let snippet = compact_lines(lines, *scroll, 4);
            tree.document(
                NODE_EDITOR_BODY,
                el.body,
                &format!("Editor Buffer ({title})"),
                &snippet,
                true,
            );
            tree.button(NODE_EDITOR_SAVE, el.btn_save, "Save File", true, false);
            tree.button(NODE_EDITOR_CANCEL, el.btn_cancel, "Cancel Editor", true, false);
            let info_rect = Rect::new(
                el.footer.left + 8,
                el.footer.top + 4,
                el.btn_save.left - 8,
                el.footer.bottom - 4,
            );
            let info = format!(
                "Ln {}, Col {} | {} lines",
                cursor_row + 1,
                cursor_col + 1,
                lines.len()
            );
            tree.label_val(NODE_EDITOR_STATUS, info_rect, "Editor Cursor", &info);
            tree.label_val(NODE_STATUS, layout.status_bar, "Status", &engine.status);
            return tree;
        }
        ModalState::Input {
            title,
            prompt,
            value,
            error,
            ..
        } => {
            let dl = dialog_modal_layout();
            tree.push(
                NODE_DIALOG_HEADER,
                Role::Dialog,
                ST_VISIBLE,
                dl.header,
                title,
                "",
            );
            let prompt_rect = Rect::new(
                dl.card.left + 16,
                dl.card.top + 46,
                dl.card.right - 16,
                dl.input.top - 4,
            );
            tree.label_val(NODE_DIALOG_PROMPT, prompt_rect, "Dialog Prompt", prompt);
            tree.textbox(NODE_DIALOG_INPUT, dl.input, "Dialog Input", value, true);
            tree.button(NODE_DIALOG_OK, dl.btn_ok, "Confirm", true, false);
            tree.button(NODE_DIALOG_CANCEL, dl.btn_cancel, "Cancel", true, false);
            if !error.is_empty() {
                let err_rect = Rect::new(
                    dl.card.left + 16,
                    dl.input.bottom + 4,
                    dl.card.right - 16,
                    dl.btn_ok.top - 4,
                );
                tree.label_val(NODE_DIALOG_ERROR, err_rect, "Dialog Error", error);
            }
            tree.label_val(NODE_STATUS, layout.status_bar, "Status", &engine.status);
            return tree;
        }
        ModalState::ConfirmDelete { targets, summary } => {
            let dl = dialog_modal_layout();
            tree.push(
                NODE_DELETE_HEADER,
                Role::Dialog,
                ST_VISIBLE,
                dl.header,
                "F8 Safe Delete Confirmation",
                "",
            );
            let sum_rect = Rect::new(
                dl.card.left + 18,
                dl.header.bottom + 10,
                dl.card.right - 18,
                dl.btn_ok.top - 8,
            );
            let detail = if let Some(first) = targets.first() {
                format!("{summary} ({first})")
            } else {
                summary.clone()
            };
            tree.label_val(NODE_DELETE_SUMMARY, sum_rect, "Delete Target", &detail);
            tree.button(NODE_DELETE_OK, dl.btn_ok, "Confirm Delete", true, false);
            tree.button(NODE_DELETE_CANCEL, dl.btn_cancel, "Cancel Delete", true, false);
            tree.label_val(NODE_STATUS, layout.status_bar, "Status", &engine.status);
            return tree;
        }
        ModalState::None => {}
    }

    // 1. Bookmark navigation tabs
    let active_cwd = engine.active_pane().cwd.as_str();
    tree.tab(NODE_TAB_HOME, layout.btn_home, "Home", active_cwd == HOME_DIR, false);
    tree.tab(
        NODE_TAB_WORK,
        layout.btn_work,
        "Work",
        active_cwd == WORKSPACE_DIR,
        false,
    );
    tree.tab(
        NODE_TAB_DOCS,
        layout.btn_docs,
        "Docs",
        active_cwd == WORKSPACE_DOCS_DIR,
        false,
    );
    tree.tab(NODE_TAB_APPS, layout.btn_apps, "Apps", active_cwd == APPS_DIR, false);

    // 2. Left & Right pane switcher tabs (carry full current working directory in value)
    let left_active = engine.active == PaneSide::Left;
    let right_active = engine.active == PaneSide::Right;
    push_pane_tab(
        &mut tree,
        NODE_PANE_LEFT,
        layout.left.path_text,
        "Left Pane",
        &engine.left.cwd,
        left_active,
        left_active && !engine.filter_focused,
    );
    push_pane_tab(
        &mut tree,
        NODE_PANE_RIGHT,
        layout.right.path_text,
        "Right Pane",
        &engine.right.cwd,
        right_active,
        right_active && !engine.filter_focused,
    );

    // 3. Toolbar filter & action controls
    let filter_text = engine.active_pane().filter.as_str();
    let has_filter = !filter_text.is_empty();
    let filter_rect = if has_filter {
        Rect::new(
            layout.filter_box.left,
            layout.filter_box.top,
            layout.filter_clear.left - 1,
            layout.filter_box.bottom,
        )
    } else {
        layout.filter_box
    };
    tree.textbox(
        NODE_FILTER_BOX,
        filter_rect,
        "Filter Active Pane",
        filter_text,
        engine.filter_focused,
    );
    if has_filter {
        tree.button(NODE_FILTER_CLEAR, layout.filter_clear, "Clear Filter", true, false);
    }
    tree.button(NODE_BTN_SWAP, layout.btn_swap, "Swap Panes", true, false);
    tree.button(NODE_BTN_SYNC, layout.btn_sync, "Sync Panes", true, false);
    tree.checkbox(
        NODE_CHK_HIDDEN,
        layout.btn_hidden,
        "Show Hidden Files",
        engine.show_hidden,
        true,
    );
    tree.checkbox(
        NODE_CHK_PREVIEW,
        layout.btn_preview,
        "Quick Preview",
        engine.preview_open,
        true,
    );
    tree.button(NODE_BTN_REFRESH, layout.btn_refresh, "Refresh Panes", true, false);

    // 4. Pane header buttons & sort headers
    tree.button(
        NODE_LEFT_UP,
        layout.left.up_btn,
        "Left Parent Directory",
        engine.left.cwd != "/",
        false,
    );
    tree.button(NODE_LEFT_SYNC, layout.left.eq_btn, "Sync Right to Left", true, false);
    tree.button(
        NODE_LEFT_SORT_NAME,
        layout.left.col_name,
        "Sort Left by Name",
        true,
        engine.left.sort_col == SortColumn::Name,
    );
    tree.button(
        NODE_LEFT_SORT_EXT,
        layout.left.col_ext,
        "Sort Left by Ext",
        true,
        engine.left.sort_col == SortColumn::Ext,
    );
    tree.button(
        NODE_LEFT_SORT_SIZE,
        layout.left.col_size,
        "Sort Left by Size",
        true,
        engine.left.sort_col == SortColumn::Size,
    );

    tree.button(
        NODE_RIGHT_UP,
        layout.right.up_btn,
        "Right Parent Directory",
        engine.right.cwd != "/",
        false,
    );
    tree.button(NODE_RIGHT_SYNC, layout.right.eq_btn, "Sync Left to Right", true, false);
    tree.button(
        NODE_RIGHT_SORT_NAME,
        layout.right.col_name,
        "Sort Right by Name",
        true,
        engine.right.sort_col == SortColumn::Name,
    );
    tree.button(
        NODE_RIGHT_SORT_EXT,
        layout.right.col_ext,
        "Sort Right by Ext",
        true,
        engine.right.sort_col == SortColumn::Ext,
    );
    tree.button(
        NODE_RIGHT_SORT_SIZE,
        layout.right.col_size,
        "Sort Right by Size",
        true,
        engine.right.sort_col == SortColumn::Size,
    );

    // 5. F-Key action bar
    tree.button(NODE_FKEY_VIEW, layout.fkeys[0].1, "F3 View", true, false);
    tree.button(NODE_FKEY_EDIT, layout.fkeys[1].1, "F4 Edit", true, false);
    tree.button(NODE_FKEY_COPY, layout.fkeys[2].1, "F5 Copy", true, false);
    tree.button(NODE_FKEY_MOVE, layout.fkeys[3].1, "F6 Move", true, false);
    tree.button(NODE_FKEY_RENAME, layout.fkeys[4].1, "Rename", true, false);
    tree.button(NODE_FKEY_MKDIR, layout.fkeys[5].1, "F7 MkDir", true, false);
    tree.button(NODE_FKEY_DELETE, layout.fkeys[6].1, "F8 Delete", true, false);

    // 6. Quick Preview controls & readable outputs
    if let Some(pl) = &layout.preview {
        let p = &engine.preview;
        tree.button(NODE_PREVIEW_INSPECT, pl.inspect_btn, "Inspect (F3)", true, false);
        tree.button(
            NODE_PREVIEW_COPY_PATH,
            pl.copy_path_btn,
            "Copy Path",
            !p.path.is_empty(),
            false,
        );
        tree.tab(
            NODE_PREVIEW_TEXT_MODE,
            pl.mode_text_btn,
            "Preview Text Mode",
            engine.preview_mode == PreviewMode::Text,
            false,
        );
        tree.tab(
            NODE_PREVIEW_HEX_MODE,
            pl.mode_hex_btn,
            "Preview Hex Mode",
            engine.preview_mode == PreviewMode::Hex,
            false,
        );

        let meta_val = if p.is_dir {
            format!("{} ({}, {} items)", p.name, p.kind.label(), p.item_count)
        } else {
            format!(
                "{} ({}, {}, {} ln)",
                p.name,
                p.kind.label(),
                format_size(p.size),
                p.line_count
            )
        };
        tree.label_val(NODE_PREVIEW_ITEM_META, pl.meta_header, "Selected Item", &meta_val);

        let meta_body = Rect::new(
            pl.meta_card.left + 8,
            pl.meta_header.bottom + 2,
            pl.meta_card.right - 8,
            pl.inspect_btn.top - 2,
        );
        tree.label_val(NODE_PREVIEW_ITEM_PATH, meta_body, "Selected Path", &p.path);

        let preview_lines = match engine.preview_mode {
            PreviewMode::Text => &p.text_lines,
            PreviewMode::Hex => &p.hex_lines,
        };
        let snippet = compact_lines(preview_lines, 0, 3);
        tree.panel(
            NODE_PREVIEW_CONTENT,
            pl.content_body,
            "Quick Preview Content",
            &snippet,
        );
    }

    // 7. ScrollArea containers + hierarchical visible entries in Left and Right panes
    let left_list_val = format!(
        "{} ({} items, scroll {})",
        engine.left.cwd,
        engine.left.entries.len(),
        engine.left.scroll
    );
    tree.push(
        NODE_LEFT_LIST,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        layout.left.list_rect,
        "Left File List",
        &left_list_val,
    );
    let right_list_val = format!(
        "{} ({} items, scroll {})",
        engine.right.cwd,
        engine.right.entries.len(),
        engine.right.scroll
    );
    tree.push(
        NODE_RIGHT_LIST,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        layout.right.list_rect,
        "Right File List",
        &right_list_val,
    );

    push_pane_rows(
        &mut tree,
        engine,
        PaneSide::Left,
        layout,
        NODE_LEFT_LIST,
        NODE_LEFT_ROW_BASE,
        NODE_LEFT_ROW_END,
        "Left",
    );
    push_pane_rows(
        &mut tree,
        engine,
        PaneSide::Right,
        layout,
        NODE_RIGHT_LIST,
        NODE_RIGHT_ROW_BASE,
        NODE_RIGHT_ROW_END,
        "Right",
    );

    // 8. Summaries & Status bar readouts
    tree.label_val(NODE_STATUS, layout.status_bar, "Status", &engine.status);
    let left_sum = pane_footer_semantic_value(engine.pane(PaneSide::Left));
    let right_sum = pane_footer_semantic_value(engine.pane(PaneSide::Right));
    tree.label_val(NODE_LEFT_SUMMARY, layout.left.footer, "Left Pane Summary", &left_sum);
    tree.label_val(
        NODE_RIGHT_SUMMARY,
        layout.right.footer,
        "Right Pane Summary",
        &right_sum,
    );

    tree
}

fn parse_pane_side(tok: &str) -> Option<PaneSide> {
    if verb_eq(tok, "left") || verb_eq(tok, "l") {
        Some(PaneSide::Left)
    } else if verb_eq(tok, "right") || verb_eq(tok, "r") {
        Some(PaneSide::Right)
    } else {
        None
    }
}

fn handle_pane_scroll(
    engine: &mut CommanderEngine,
    side: PaneSide,
    vr: usize,
    raw: &str,
) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = engine.pane(side).entries.len().saturating_sub(vr.max(1));
    if verb_eq(s, "up") {
        engine.scroll_pane(side, -1, vr);
    } else if verb_eq(s, "down") {
        engine.scroll_pane(side, 1, vr);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        engine.scroll_pane(side, -(vr as isize), vr);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        engine.scroll_pane(side, vr as isize, vr);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        engine.pane_mut(side).scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        engine.pane_mut(side).scroll = max_scroll;
    } else if let Some(next) =
        parse_adjust_delta(s, engine.pane(side).scroll as i32, 3, 0, max_scroll as i32)
    {
        engine.pane_mut(side).scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    SemanticOutcome::Ok
}

fn handle_pane_cursor_adjust<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &F,
    side: PaneSide,
    vr: usize,
    raw: &str,
) -> SemanticOutcome {
    let count = engine.pane(side).entries.len();
    if count == 0 {
        return SemanticOutcome::Ok;
    }
    let cur = engine.pane(side).cursor as i32;
    let Some(next) = parse_adjust_delta(raw, cur, 1, 0, (count - 1) as i32) else {
        return SemanticOutcome::Unsupported;
    };
    engine.active = side;
    engine.pane_mut(side).cursor = next.max(0) as usize;
    engine.pane_mut(side).ensure_cursor_visible(vr);
    engine.refresh_preview(fs);
    SemanticOutcome::Ok
}

fn handle_viewer_scroll_arg(engine: &mut CommanderEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let vl = viewer_modal_layout();
    if verb_eq(s, "up") {
        engine.viewer_scroll(-1, vl.visible_lines);
    } else if verb_eq(s, "down") {
        engine.viewer_scroll(1, vl.visible_lines);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        engine.viewer_scroll(-(vl.visible_lines as isize), vl.visible_lines);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        engine.viewer_scroll(vl.visible_lines as isize, vl.visible_lines);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        engine.viewer_scroll(-100_000, vl.visible_lines);
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        engine.viewer_scroll(100_000, vl.visible_lines);
    } else if let Some(delta) = parse_adjust_delta(s, 0, 3, -100_000, 100_000) {
        engine.viewer_scroll(delta as isize, vl.visible_lines);
    } else {
        return SemanticOutcome::Unsupported;
    }
    SemanticOutcome::Ok
}

fn resolve_entry_path(cwd: &str, arg: &str) -> String {
    let t = arg.trim();
    if t.starts_with('/') {
        normalize_path(t)
    } else {
        join_path(cwd, t)
    }
}

fn select_entry_by_name_or_index<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &F,
    arg: &str,
    vr: usize,
) -> bool {
    let trimmed = arg.trim();
    if trimmed.is_empty() {
        return false;
    }
    let side = engine.active;
    if let Some(pos) = engine
        .pane(side)
        .entries
        .iter()
        .position(|e| e.name.eq_ignore_ascii_case(trimmed))
    {
        engine.pane_mut(side).cursor = pos;
        engine.pane_mut(side).ensure_cursor_visible(vr);
        engine.refresh_preview(fs);
        return true;
    }
    if let Ok(idx) = trimmed.parse::<usize>() {
        if idx < engine.pane(side).entries.len() {
            engine.pane_mut(side).cursor = idx;
            engine.pane_mut(side).ensure_cursor_visible(vr);
            engine.refresh_preview(fs);
            return true;
        }
    }
    false
}

/// Execute a Semantic Control v3 command on `NID_APP_CTL`.
pub fn execute_command<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &mut F,
    layout: &mut AppLayout,
    raw: &str,
    effects: &mut SemanticSideEffects,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();
    let vr = layout.left.visible_rows;

    if verb_eq(verb, "modal") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "ok") || verb_eq(tok, "confirm") {
            match &engine.modal {
                ModalState::Input { .. } | ModalState::ConfirmDelete { .. } => {
                    engine.confirm_modal(fs, vr);
                    engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.modal", "ok", "confirmed");
                    return SemanticOutcome::Ok;
                }
                ModalState::Editor { .. } => {
                    engine.save_editor(fs, vr);
                    engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.modal", "save", "saved");
                    return SemanticOutcome::Ok;
                }
                _ => return SemanticOutcome::Unsupported,
            }
        } else if verb_eq(tok, "save") {
            if matches!(engine.modal, ModalState::Editor { .. }) {
                engine.save_editor(fs, vr);
                engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.modal", "save", "saved");
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        } else if verb_eq(tok, "cancel") || verb_eq(tok, "close") {
            engine.cancel_modal();
            engine.set_status("Modal closed", StatusKind::Info);
            engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.modal", "close", "closed");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        engine.set_status(
            "Cmds: pane cd select open mark filter swap sync sort hidden preview scroll view edit write copy move rename mkdir delete modal",
            StatusKind::Info,
        );
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.help", "dualpane", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(engine, layout);
        engine.set_status(
            format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len()),
            StatusKind::Info,
        );
        engine.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.schema",
            "dualpane",
            &format!("{} cmds {}B", COMMANDS.len(), js.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let active_lbl = if engine.active == PaneSide::Left { "Left" } else { "Right" };
        engine.set_status(
            format!(
                "Active: {} ({}) | Other: {} | Hidden:{} | Preview:{}/{:?}",
                active_lbl,
                engine.active_pane().cwd,
                engine.other_pane().cwd,
                if engine.show_hidden { "ON" } else { "OFF" },
                if engine.preview_open { "ON" } else { "OFF" },
                engine.preview_mode
            ),
            StatusKind::Info,
        );
        engine.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.status", "dualpane", &engine.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "pane") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() || verb_eq(tok, "toggle") {
            engine.toggle_active_pane(fs);
        } else if let Some(side) = parse_pane_side(tok) {
            engine.switch_pane(fs, side);
        } else {
            return SemanticOutcome::Unsupported;
        }
        effects.persist = true;
        engine.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.pane",
            if engine.active == PaneSide::Left { "left" } else { "right" },
            &engine.active_pane().cwd.clone(),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cd") {
        let target_side = parse_kv_arg(args, "pane")
            .and_then(parse_pane_side)
            .unwrap_or(engine.active);
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() || tok.contains('=') {
            return SemanticOutcome::Unsupported;
        }
        engine.filter_focused = false;
        let ok = if verb_eq(tok, "home") {
            engine.navigate_pane(fs, target_side, HOME_DIR, None, vr)
        } else if verb_eq(tok, "work") || verb_eq(tok, "workspace") {
            engine.navigate_pane(fs, target_side, WORKSPACE_DIR, None, vr)
        } else if verb_eq(tok, "docs") {
            engine.navigate_pane(fs, target_side, WORKSPACE_DOCS_DIR, None, vr)
        } else if verb_eq(tok, "apps") {
            engine.navigate_pane(fs, target_side, APPS_DIR, None, vr)
        } else if tok == ".." {
            engine.go_parent(fs, target_side, vr);
            true
        } else {
            let dest = resolve_entry_path(&engine.pane(target_side).cwd, tok);
            engine.navigate_pane(fs, target_side, &dest, None, vr)
        };
        if ok {
            effects.persist = true;
            engine.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "cmd.cd",
                &engine.pane(target_side).cwd.clone(),
                "ok",
            );
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "select") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(tok, "first") || verb_eq(tok, "home") {
            engine.jump_cursor(fs, false, vr);
        } else if verb_eq(tok, "last") || verb_eq(tok, "end") {
            engine.jump_cursor(fs, true, vr);
        } else if verb_eq(tok, "up") {
            engine.move_cursor(fs, -1, vr);
        } else if verb_eq(tok, "down") {
            engine.move_cursor(fs, 1, vr);
        } else if !select_entry_by_name_or_index(engine, fs, args, vr) {
            return SemanticOutcome::Unsupported;
        }
        let sel = engine
            .active_pane()
            .selected_entry()
            .map(|e| e.name.clone())
            .unwrap_or_default();
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.select", &sel, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "open") {
        if !args.trim().is_empty() && !select_entry_by_name_or_index(engine, fs, args, vr) {
            return SemanticOutcome::Unsupported;
        }
        engine.enter_selected(fs, vr);
        effects.persist = true;
        engine.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.open", &engine.active_pane().cwd.clone(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mark") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() || verb_eq(tok, "toggle") {
            engine.toggle_mark_current(fs, vr);
        } else if verb_eq(tok, "all") {
            engine.toggle_select_all();
        } else if verb_eq(tok, "clear") {
            engine.active_pane_mut().marked.clear();
            engine.set_status("Cleared all marks in active pane", StatusKind::Info);
        } else {
            if !select_entry_by_name_or_index(engine, fs, args, vr) {
                return SemanticOutcome::Unsupported;
            }
            engine.toggle_mark_current(fs, vr);
        }
        engine.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.mark", tok, &format!("{} marked", engine.active_pane().marked.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter") {
        let t = args.trim();
        if t.is_empty() || verb_eq(t, "clear") {
            engine.clear_filter(fs, vr);
        } else {
            let clipped: String = t.chars().filter(|c| !c.is_control()).take(32).collect();
            engine.apply_filter(fs, clipped, vr);
        }
        engine.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.filter", &engine.active_pane().filter.clone(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "swap") {
        engine.filter_focused = false;
        engine.swap_panes(fs, vr);
        effects.persist = true;
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.swap", "panes", "swapped");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sync") {
        let (tok, _) = parse_command_line(args);
        let side = if tok.is_empty() {
            engine.active
        } else if let Some(s) = parse_pane_side(tok) {
            s
        } else {
            return SemanticOutcome::Unsupported;
        };
        engine.filter_focused = false;
        engine.sync_pane_to(fs, side, vr);
        effects.persist = true;
        engine.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.sync", &engine.pane(side).cwd.clone(), "synced");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "sort") {
        let (col_tok, rest) = parse_command_line(args);
        let col = if verb_eq(col_tok, "name") {
            SortColumn::Name
        } else if verb_eq(col_tok, "ext") {
            SortColumn::Ext
        } else if verb_eq(col_tok, "size") {
            SortColumn::Size
        } else {
            return SemanticOutcome::Unsupported;
        };
        let side = parse_kv_arg(args, "pane")
            .and_then(parse_pane_side)
            .unwrap_or(engine.active);
        engine.set_sort(fs, side, col, vr);
        let (dir_tok, _) = parse_command_line(rest);
        if verb_eq(dir_tok, "asc") && engine.pane(side).sort_dir != SortDir::Asc {
            engine.set_sort(fs, side, col, vr);
        } else if verb_eq(dir_tok, "desc") && engine.pane(side).sort_dir != SortDir::Desc {
            engine.set_sort(fs, side, col, vr);
        }
        effects.persist = true;
        engine.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.sort", col_tok, &engine.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "hidden") {
        let a = args.trim();
        let target = if a.is_empty() || verb_eq(a, "toggle") {
            !engine.show_hidden
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            true
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if target != engine.show_hidden {
            engine.toggle_hidden(fs, vr);
        }
        effects.persist = true;
        engine.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.hidden",
            "dotfiles",
            if engine.show_hidden { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "preview") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() || verb_eq(tok, "toggle") {
            let next_layout = AppLayout::compute(!engine.preview_open);
            engine.toggle_preview(fs, next_layout.left.visible_rows);
            *layout = next_layout;
        } else if verb_eq(tok, "on") || tok == "1" {
            if !engine.preview_open {
                let next_layout = AppLayout::compute(true);
                engine.toggle_preview(fs, next_layout.left.visible_rows);
                *layout = next_layout;
            }
        } else if verb_eq(tok, "off") || tok == "0" {
            if engine.preview_open {
                let next_layout = AppLayout::compute(false);
                engine.toggle_preview(fs, next_layout.left.visible_rows);
                *layout = next_layout;
            }
        } else if verb_eq(tok, "text") {
            engine.preview_mode = PreviewMode::Text;
            if let ModalState::Viewer { mode, scroll, .. } = &mut engine.modal {
                *mode = PreviewMode::Text;
                *scroll = 0;
            }
            engine.set_status("Preview mode: Text", StatusKind::Info);
        } else if verb_eq(tok, "hex") {
            engine.preview_mode = PreviewMode::Hex;
            if let ModalState::Viewer { mode, scroll, .. } = &mut engine.modal {
                *mode = PreviewMode::Hex;
                *scroll = 0;
            }
            engine.set_status("Preview mode: Hex", StatusKind::Info);
        } else {
            return SemanticOutcome::Unsupported;
        }
        effects.persist = true;
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.preview", tok, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "refresh") {
        engine.reload_both(fs, vr);
        engine.set_status("Reloaded both panes", StatusKind::Info);
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.refresh", "panes", "reloaded");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        if matches!(engine.modal, ModalState::Viewer { .. }) {
            let (dir, _) = parse_command_line(args);
            let res = handle_viewer_scroll_arg(engine, dir);
            if res == SemanticOutcome::Ok {
                engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.scroll", "viewer", dir);
            }
            return res;
        }
        let side = parse_kv_arg(args, "pane")
            .and_then(parse_pane_side)
            .unwrap_or(engine.active);
        let (dir, _) = parse_command_line(args);
        let res = handle_pane_scroll(engine, side, vr, dir);
        if res == SemanticOutcome::Ok {
            engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.scroll", "pane", dir);
        }
        return res;
    }

    if verb_eq(verb, "view") {
        if !args.trim().is_empty() && !select_entry_by_name_or_index(engine, fs, args, vr) {
            return SemanticOutcome::Unsupported;
        }
        engine.open_viewer(fs);
        engine.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.view", &engine.preview.name.clone(), "viewer");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "edit") {
        if !args.trim().is_empty() && !select_entry_by_name_or_index(engine, fs, args, vr) {
            return SemanticOutcome::Unsupported;
        }
        engine.open_editor(fs);
        engine.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.edit", &engine.preview.name.clone(), "editor");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "write") {
        let (tok, rest) = parse_command_line(args);
        if tok.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let target = resolve_entry_path(&engine.active_pane().cwd, tok);
        if is_protected_path(&target) {
            engine.sem_log.log_error(ts, NID_APP_CTL, "cmd.write", &target, "protected path");
            return SemanticOutcome::Unsupported;
        }
        let content = parse_kv_arg(rest, "content").unwrap_or(rest).replace("\\n", "\n");
        if let Err(e) = fs.write_file(&target, content.as_bytes()) {
            engine.sem_log.log_error(ts, NID_APP_CTL, "cmd.write", &target, &e.message);
            engine.set_status(format!("Write failed: {}", e.message), StatusKind::Error);
            return SemanticOutcome::Unsupported;
        }
        engine.sem_log.log_file(ts, LogActor::Agent, "file.write", &target, &format!("{}B", content.len()));
        engine.reload_both(fs, vr);
        engine.set_status(format!("Wrote {} ({} B)", file_name(&target), content.len()), StatusKind::Success);
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.write", &target, &format!("{}B", content.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mkdir") {
        let name = args.trim();
        if !is_valid_name(name) {
            return SemanticOutcome::Unsupported;
        }
        let cwd = engine.active_pane().cwd.clone();
        let path = join_path(&cwd, name);
        if let Err(e) = fs.mkdir(&path) {
            engine.sem_log.log_error(ts, NID_APP_CTL, "cmd.mkdir", &path, &e.message);
            engine.set_status(format!("MkDir failed: {}", e.message), StatusKind::Error);
            return SemanticOutcome::Unsupported;
        }
        engine.sem_log.log_file(ts, LogActor::Agent, "file.mkdir", &path, "created");
        let side = engine.active;
        engine.reload_pane(fs, side, Some(name), vr);
        engine.reload_pane(fs, side.other(), None, vr);
        engine.refresh_preview(fs);
        engine.set_status(format!("Created directory '{name}'"), StatusKind::Success);
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.mkdir", &path, "created");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "copy") {
        let cwd = engine.active_pane().cwd.clone();
        let other_cwd = engine.other_pane().cwd.clone();
        let sources: Vec<String> = if let Some(s) = parse_kv_arg(args, "src") {
            alloc::vec![resolve_entry_path(&cwd, s)]
        } else {
            let tgts = engine.active_pane().action_targets();
            if tgts.is_empty() {
                return SemanticOutcome::Unsupported;
            }
            tgts.iter().map(|e| join_path(&cwd, &e.name)).collect()
        };
        let dst_raw = parse_kv_arg(args, "dst").unwrap_or(&other_cwd);
        let dst_norm = resolve_entry_path(&cwd, dst_raw);
        let mut total = CopyStats::default();
        for src in &sources {
            let final_dst = match fs.stat(&dst_norm) {
                Ok(st) if st.is_dir => join_path(&dst_norm, file_name(src)),
                _ if sources.len() == 1 => dst_norm.clone(),
                _ => return SemanticOutcome::Unsupported,
            };
            match fs.copy_entry(src, &final_dst) {
                Ok(s) => {
                    engine.sem_log.log_file(ts, LogActor::Agent, "file.copy", &final_dst, &format!("{}B", s.bytes));
                    total.files += s.files;
                    total.dirs += s.dirs;
                    total.bytes += s.bytes;
                }
                Err(e) => {
                    engine.sem_log.log_error(ts, NID_APP_CTL, "cmd.copy", src, &e.message);
                    engine.set_status(format!("Copy failed: {}", e.message), StatusKind::Error);
                    return SemanticOutcome::Unsupported;
                }
            }
        }
        engine.active_pane_mut().marked.clear();
        engine.reload_both(fs, vr);
        engine.set_status(
            format!(
                "Copied {} {}, {} {} ({})",
                total.files,
                plural(total.files, "file", "files"),
                total.dirs,
                plural(total.dirs, "dir", "dirs"),
                format_size(total.bytes)
            ),
            StatusKind::Success,
        );
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.copy", &dst_norm, &format!("{}B", total.bytes));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "move") {
        let cwd = engine.active_pane().cwd.clone();
        let other_cwd = engine.other_pane().cwd.clone();
        let sources: Vec<String> = if let Some(s) = parse_kv_arg(args, "src") {
            alloc::vec![resolve_entry_path(&cwd, s)]
        } else {
            let tgts = engine.active_pane().action_targets();
            if tgts.is_empty() {
                return SemanticOutcome::Unsupported;
            }
            tgts.iter().map(|e| join_path(&cwd, &e.name)).collect()
        };
        if sources.iter().any(|p| is_protected_path(p)) {
            engine.sem_log.log_error(ts, NID_APP_CTL, "cmd.move", "protected", "refused");
            return SemanticOutcome::Unsupported;
        }
        let dst_raw = parse_kv_arg(args, "dst").unwrap_or(&other_cwd);
        let dst_norm = resolve_entry_path(&cwd, dst_raw);
        let mut moved = 0usize;
        for src in &sources {
            let final_dst = match fs.stat(&dst_norm) {
                Ok(st) if st.is_dir => join_path(&dst_norm, file_name(src)),
                _ if sources.len() == 1 => dst_norm.clone(),
                _ => return SemanticOutcome::Unsupported,
            };
            if let Err(e) = fs.rename(src, &final_dst) {
                engine.sem_log.log_error(ts, NID_APP_CTL, "cmd.move", src, &e.message);
                engine.set_status(format!("Move failed: {}", e.message), StatusKind::Error);
                return SemanticOutcome::Unsupported;
            }
            engine.sem_log.log_file(ts, LogActor::Agent, "file.move", &final_dst, &format!("from {}", file_name(src)));
            moved += 1;
        }
        engine.active_pane_mut().marked.clear();
        engine.reload_both(fs, vr);
        engine.set_status(format!("Moved {moved} {}", plural(moved, "item", "items")), StatusKind::Success);
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.move", &dst_norm, &format!("{moved} items"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "rename") {
        let cwd = engine.active_pane().cwd.clone();
        let (new_name, _) = parse_command_line(args);
        if !is_valid_name(new_name) {
            return SemanticOutcome::Unsupported;
        }
        let src = if let Some(s) = parse_kv_arg(args, "src") {
            resolve_entry_path(&cwd, s)
        } else {
            let Some(entry) = engine.active_pane().selected_entry() else {
                return SemanticOutcome::Unsupported;
            };
            if entry.is_parent {
                return SemanticOutcome::Unsupported;
            }
            join_path(&cwd, &entry.name)
        };
        if is_protected_path(&src) {
            engine.sem_log.log_error(ts, NID_APP_CTL, "cmd.rename", &src, "protected");
            return SemanticOutcome::Unsupported;
        }
        let dst = join_path(&parent_path(&src), new_name);
        if let Err(e) = fs.rename(&src, &dst) {
            engine.sem_log.log_error(ts, NID_APP_CTL, "cmd.rename", &src, &e.message);
            engine.set_status(format!("Rename failed: {}", e.message), StatusKind::Error);
            return SemanticOutcome::Unsupported;
        }
        engine.sem_log.log_file(ts, LogActor::Agent, "file.rename", &dst, &format!("from {}", file_name(&src)));
        let side = engine.active;
        engine.reload_pane(fs, side, Some(new_name), vr);
        engine.reload_pane(fs, side.other(), None, vr);
        engine.refresh_preview(fs);
        engine.set_status(format!("Renamed '{}' -> '{new_name}'", file_name(&src)), StatusKind::Success);
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.rename", &dst, "renamed");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "delete") {
        let cwd = engine.active_pane().cwd.clone();
        let targets: Vec<String> = if !args.trim().is_empty() {
            alloc::vec![resolve_entry_path(&cwd, args)]
        } else {
            let tgts = engine.active_pane().action_targets();
            if tgts.is_empty() {
                return SemanticOutcome::Unsupported;
            }
            tgts.iter().map(|e| join_path(&cwd, &e.name)).collect()
        };
        let mut deleted = 0usize;
        for p in &targets {
            if is_protected_path(p) {
                engine.sem_log.log_error(ts, NID_APP_CTL, "cmd.delete", p, "protected path");
                engine.set_status(format!("Blocked protected path: {p}"), StatusKind::Error);
                return SemanticOutcome::Unsupported;
            }
            match fs.delete_entry(p) {
                Ok(n) => {
                    deleted += n.max(1);
                    engine.sem_log.log_file(ts, LogActor::Agent, "file.delete", p, &format!("{} entries", n.max(1)));
                }
                Err(e) => {
                    engine.sem_log.log_error(ts, NID_APP_CTL, "cmd.delete", p, &e.message);
                    engine.set_status(format!("Delete failed: {}", e.message), StatusKind::Error);
                    return SemanticOutcome::Unsupported;
                }
            }
        }
        engine.active_pane_mut().marked.clear();
        engine.reload_both(fs, vr);
        engine.set_status(
            format!("Deleted {} {} safely", deleted, plural(deleted, "entry", "entries")),
            StatusKind::Success,
        );
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.delete", "entries", &format!("{deleted} deleted"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "copy_path") {
        let path = engine.preview.path.clone();
        if path.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        effects.copy_clipboard = Some((path.clone(), "path"));
        engine.set_status("Copied path to clipboard", StatusKind::Success);
        engine.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.copy_path", &path, "copied");
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch a direct semantic action (`OP_SEMANTIC_ACT`) against the engine and layout.
/// Handles all 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &mut F,
    layout: &mut AppLayout,
    node_id: u32,
    action: SemanticAction<'_>,
    effects: &mut SemanticSideEffects,
) -> SemanticOutcome {
    // 0. Root Command Controller is always responsive (even while a modal is open)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(engine, fs, layout, cmd, effects)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    let vr = layout.left.visible_rows;

    // Route modal actions exclusively while a modal is active
    match &engine.modal {
        ModalState::Viewer { .. } => {
            return handle_viewer_modal_act(engine, node_id, action, effects);
        }
        ModalState::Editor { .. } => {
            return handle_editor_modal_act(engine, fs, vr, node_id, action);
        }
        ModalState::Input { .. } => {
            return handle_input_modal_act(engine, fs, vr, node_id, action);
        }
        ModalState::ConfirmDelete { .. } => {
            return handle_delete_modal_act(engine, fs, vr, node_id, action);
        }
        ModalState::None => {}
    }

    match node_id {
        NODE_TAB_HOME => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let side = engine.active;
                engine.filter_focused = false;
                engine.navigate_pane(fs, side, HOME_DIR, None, vr);
                effects.persist = true;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TAB_WORK => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let side = engine.active;
                engine.filter_focused = false;
                engine.navigate_pane(fs, side, WORKSPACE_DIR, None, vr);
                effects.persist = true;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TAB_DOCS => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let side = engine.active;
                engine.filter_focused = false;
                engine.navigate_pane(fs, side, WORKSPACE_DOCS_DIR, None, vr);
                effects.persist = true;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TAB_APPS => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let side = engine.active;
                engine.filter_focused = false;
                engine.navigate_pane(fs, side, APPS_DIR, None, vr);
                effects.persist = true;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_PANE_LEFT => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                engine.switch_pane(fs, PaneSide::Left);
                effects.persist = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_PANE_RIGHT => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                engine.switch_pane(fs, PaneSide::Right);
                effects.persist = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FILTER_BOX => match action {
            SemanticAction::SetValue(text) => {
                let clipped: String = text
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(32)
                    .collect();
                engine.filter_focused = true;
                engine.apply_filter(fs, clipped, vr);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                engine.filter_focused = true;
                engine.set_status(
                    "Type to filter active pane • Enter to keep • Esc to clear",
                    StatusKind::Info,
                );
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FILTER_CLEAR => {
            if engine.active_pane().filter.is_empty() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    engine.clear_filter(fs, vr);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_BTN_SWAP => match action {
            SemanticAction::Invoke => {
                engine.filter_focused = false;
                engine.swap_panes(fs, vr);
                effects.persist = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_SYNC => match action {
            SemanticAction::Invoke => {
                let side = engine.active;
                engine.filter_focused = false;
                engine.sync_pane_to(fs, side, vr);
                effects.persist = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_CHK_HIDDEN => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                engine.filter_focused = false;
                engine.toggle_hidden(fs, vr);
                effects.persist = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_CHK_PREVIEW => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                engine.filter_focused = false;
                let next_layout = AppLayout::compute(!engine.preview_open);
                engine.toggle_preview(fs, next_layout.left.visible_rows);
                *layout = next_layout;
                effects.persist = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_REFRESH => match action {
            SemanticAction::Invoke => {
                engine.filter_focused = false;
                engine.reload_both(fs, vr);
                engine.set_status("Reloaded both panes from /home", StatusKind::Info);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_LEFT_UP => handle_pane_up(engine, fs, PaneSide::Left, vr, action, effects),
        NODE_RIGHT_UP => handle_pane_up(engine, fs, PaneSide::Right, vr, action, effects),
        NODE_LEFT_SYNC => handle_pane_sync(engine, fs, PaneSide::Left, vr, action, effects),
        NODE_RIGHT_SYNC => handle_pane_sync(engine, fs, PaneSide::Right, vr, action, effects),
        NODE_LEFT_SORT_NAME => {
            handle_pane_sort(engine, fs, PaneSide::Left, SortColumn::Name, vr, action, effects)
        }
        NODE_LEFT_SORT_EXT => {
            handle_pane_sort(engine, fs, PaneSide::Left, SortColumn::Ext, vr, action, effects)
        }
        NODE_LEFT_SORT_SIZE => {
            handle_pane_sort(engine, fs, PaneSide::Left, SortColumn::Size, vr, action, effects)
        }
        NODE_RIGHT_SORT_NAME => {
            handle_pane_sort(engine, fs, PaneSide::Right, SortColumn::Name, vr, action, effects)
        }
        NODE_RIGHT_SORT_EXT => {
            handle_pane_sort(engine, fs, PaneSide::Right, SortColumn::Ext, vr, action, effects)
        }
        NODE_RIGHT_SORT_SIZE => {
            handle_pane_sort(engine, fs, PaneSide::Right, SortColumn::Size, vr, action, effects)
        }
        NODE_FKEY_VIEW => match action {
            SemanticAction::Invoke => {
                engine.filter_focused = false;
                engine.open_viewer(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FKEY_EDIT => match action {
            SemanticAction::Invoke => {
                engine.filter_focused = false;
                engine.open_editor(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FKEY_COPY => match action {
            SemanticAction::Invoke => {
                engine.filter_focused = false;
                engine.open_copy_modal();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FKEY_MOVE => match action {
            SemanticAction::Invoke => {
                engine.filter_focused = false;
                engine.open_move_modal();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FKEY_RENAME => match action {
            SemanticAction::Invoke => {
                engine.filter_focused = false;
                engine.open_rename_modal();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FKEY_MKDIR => match action {
            SemanticAction::Invoke => {
                engine.filter_focused = false;
                engine.open_mkdir_modal();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_FKEY_DELETE => match action {
            SemanticAction::Invoke => {
                engine.filter_focused = false;
                engine.open_delete_modal();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_PREVIEW_INSPECT => {
            if !engine.preview_open {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    engine.filter_focused = false;
                    engine.open_viewer(fs);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_PREVIEW_COPY_PATH => {
            if !engine.preview_open {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    engine.filter_focused = false;
                    let path = engine.preview.path.clone();
                    if !path.is_empty() {
                        effects.copy_clipboard = Some((path, "path"));
                        engine.set_status("Copied path to clipboard", StatusKind::Success);
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_PREVIEW_TEXT_MODE => {
            if !engine.preview_open {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                    engine.filter_focused = false;
                    engine.preview_mode = PreviewMode::Text;
                    engine.set_status("Preview mode: Text", StatusKind::Info);
                    effects.persist = true;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_PREVIEW_HEX_MODE => {
            if !engine.preview_open {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                    engine.filter_focused = false;
                    engine.preview_mode = PreviewMode::Hex;
                    engine.set_status("Preview mode: Hex", StatusKind::Info);
                    effects.persist = true;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NODE_PREVIEW_ITEM_META | NODE_PREVIEW_ITEM_PATH | NODE_PREVIEW_CONTENT => {
            if engine.preview_open {
                SemanticOutcome::Unsupported
            } else {
                SemanticOutcome::NotFound
            }
        }
        NODE_LEFT_LIST => match action {
            SemanticAction::Scroll(arg) => handle_pane_scroll(engine, PaneSide::Left, vr, arg),
            SemanticAction::Adjust(arg) => handle_pane_cursor_adjust(engine, fs, PaneSide::Left, vr, arg),
            SemanticAction::Focus | SemanticAction::Select => {
                engine.switch_pane(fs, PaneSide::Left);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_RIGHT_LIST => match action {
            SemanticAction::Scroll(arg) => handle_pane_scroll(engine, PaneSide::Right, vr, arg),
            SemanticAction::Adjust(arg) => handle_pane_cursor_adjust(engine, fs, PaneSide::Right, vr, arg),
            SemanticAction::Focus | SemanticAction::Select => {
                engine.switch_pane(fs, PaneSide::Right);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_LEFT_ROW_BASE..=NODE_LEFT_ROW_END => {
            let row_i = (node_id - NODE_LEFT_ROW_BASE) as usize;
            handle_pane_row(engine, fs, layout, PaneSide::Left, row_i, action, effects)
        }
        NODE_RIGHT_ROW_BASE..=NODE_RIGHT_ROW_END => {
            let row_i = (node_id - NODE_RIGHT_ROW_BASE) as usize;
            handle_pane_row(engine, fs, layout, PaneSide::Right, row_i, action, effects)
        }
        NODE_STATUS | NODE_LEFT_SUMMARY | NODE_RIGHT_SUMMARY => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

fn handle_pane_up<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &F,
    side: PaneSide,
    vr: usize,
    action: SemanticAction<'_>,
    effects: &mut SemanticSideEffects,
) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke => {
            engine.active = side;
            engine.filter_focused = false;
            engine.go_parent(fs, side, vr);
            effects.persist = true;
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}

fn handle_pane_sync<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &F,
    side: PaneSide,
    vr: usize,
    action: SemanticAction<'_>,
    effects: &mut SemanticSideEffects,
) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke => {
            engine.active = side;
            engine.filter_focused = false;
            engine.sync_pane_to(fs, side, vr);
            effects.persist = true;
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}

fn handle_pane_sort<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &F,
    side: PaneSide,
    col: SortColumn,
    vr: usize,
    action: SemanticAction<'_>,
    effects: &mut SemanticSideEffects,
) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
            engine.filter_focused = false;
            engine.set_sort(fs, side, col, vr);
            effects.persist = true;
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}

fn handle_pane_row<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &F,
    layout: &AppLayout,
    side: PaneSide,
    row_i: usize,
    action: SemanticAction<'_>,
    effects: &mut SemanticSideEffects,
) -> SemanticOutcome {
    let pl = layout.pane(side);
    let vr = pl.visible_rows;
    if let SemanticAction::Scroll(arg) = action {
        return handle_pane_scroll(engine, side, vr, arg);
    }
    let pane = engine.pane(side);
    if row_i >= vr || pane.scroll + row_i >= pane.entries.len() {
        return SemanticOutcome::NotFound;
    }
    match action {
        SemanticAction::Select | SemanticAction::Focus => {
            engine.select_row(fs, side, row_i, vr);
            SemanticOutcome::Ok
        }
        SemanticAction::Invoke => {
            engine.select_row(fs, side, row_i, vr);
            engine.enter_selected(fs, vr);
            effects.persist = true;
            SemanticOutcome::Ok
        }
        SemanticAction::Toggle => {
            engine.toggle_mark_at(fs, side, row_i, vr);
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}

fn handle_viewer_modal_act(
    engine: &mut CommanderEngine,
    node_id: u32,
    action: SemanticAction<'_>,
    effects: &mut SemanticSideEffects,
) -> SemanticOutcome {
    let vl = viewer_modal_layout();
    match node_id {
        NODE_VIEWER_TEXT => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                if let ModalState::Viewer { mode, scroll, .. } = &mut engine.modal {
                    *mode = PreviewMode::Text;
                    *scroll = 0;
                }
                engine.set_status("Viewer mode: Text", StatusKind::Info);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_VIEWER_HEX => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                if let ModalState::Viewer { mode, scroll, .. } = &mut engine.modal {
                    *mode = PreviewMode::Hex;
                    *scroll = 0;
                }
                engine.set_status("Viewer mode: Hex", StatusKind::Info);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_VIEWER_COPY => match action {
            SemanticAction::Invoke => {
                let raw = match &engine.modal {
                    ModalState::Viewer { raw_text, .. } => raw_text.clone(),
                    _ => String::new(),
                };
                if !raw.is_empty() {
                    effects.copy_clipboard = Some((raw, "file preview"));
                    engine.set_status("Copied file preview to clipboard", StatusKind::Success);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_VIEWER_CLOSE => match action {
            SemanticAction::Invoke => {
                engine.cancel_modal();
                engine.set_status("Closed viewer", StatusKind::Info);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_VIEWER_BODY => match action {
            SemanticAction::Focus | SemanticAction::Select => SemanticOutcome::Ok,
            SemanticAction::Invoke => {
                engine.viewer_scroll(vl.visible_lines as isize, vl.visible_lines);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_viewer_scroll_arg(engine, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_VIEWER_HEADER | NODE_VIEWER_INFO | NODE_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

fn handle_editor_modal_act<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &mut F,
    vr: usize,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let el = editor_modal_layout();
    match node_id {
        NODE_EDITOR_BODY => match action {
            SemanticAction::Focus | SemanticAction::Select => SemanticOutcome::Ok,
            SemanticAction::SetValue(text) => {
                engine.editor_set_content(text, el.visible_lines);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                let delta: isize = if verb_eq(s, "up") {
                    -1
                } else if verb_eq(s, "down") {
                    1
                } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
                    -(el.visible_lines as isize)
                } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
                    el.visible_lines as isize
                } else if let Some(d) = parse_adjust_delta(s, 0, 3, -1000, 1000) {
                    d as isize
                } else {
                    return SemanticOutcome::Unsupported;
                };
                engine.editor_move(delta, 0, el.visible_lines);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_EDITOR_SAVE => match action {
            SemanticAction::Invoke => {
                engine.save_editor(fs, vr);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_EDITOR_CANCEL => match action {
            SemanticAction::Invoke => {
                engine.cancel_modal();
                engine.set_status("Editor closed without saving", StatusKind::Info);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_EDITOR_HEADER | NODE_EDITOR_STATUS | NODE_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

fn handle_input_modal_act<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &mut F,
    vr: usize,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let has_error = matches!(&engine.modal, ModalState::Input { error, .. } if !error.is_empty());
    match node_id {
        NODE_DIALOG_INPUT => match action {
            SemanticAction::SetValue(text) => {
                if let ModalState::Input { value, error, .. } = &mut engine.modal {
                    *value = text.chars().filter(|c| !c.is_control()).take(180).collect();
                    error.clear();
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Select | SemanticAction::Invoke => {
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_DIALOG_OK => match action {
            SemanticAction::Invoke => {
                engine.confirm_modal(fs, vr);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_DIALOG_CANCEL => match action {
            SemanticAction::Invoke => {
                engine.cancel_modal();
                engine.set_status("Action cancelled", StatusKind::Info);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_DIALOG_ERROR => {
            if has_error {
                SemanticOutcome::Unsupported
            } else {
                SemanticOutcome::NotFound
            }
        }
        NODE_DIALOG_HEADER | NODE_DIALOG_PROMPT | NODE_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

fn handle_delete_modal_act<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &mut F,
    vr: usize,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NODE_DELETE_OK => match action {
            SemanticAction::Invoke => {
                engine.confirm_modal(fs, vr);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_DELETE_CANCEL => match action {
            SemanticAction::Invoke => {
                engine.cancel_modal();
                engine.set_status("Delete cancelled", StatusKind::Info);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_DELETE_HEADER | NODE_DELETE_SUMMARY | NODE_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

// ============================================================================
// Formatting Helpers
// ============================================================================

fn push_pane_tab(
    tree: &mut SemanticTree,
    id: u32,
    rect: Rect,
    label: &str,
    cwd: &str,
    selected: bool,
    focused: bool,
) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE;
    if selected {
        st |= ST_SELECTED;
    }
    if focused {
        st |= ST_FOCUSED;
    }
    tree.push(id, Role::Tab, st, rect, label, cwd);
}

#[allow(clippy::too_many_arguments)]
fn push_pane_rows(
    tree: &mut SemanticTree,
    engine: &CommanderEngine,
    side: PaneSide,
    layout: &AppLayout,
    parent_list_id: u32,
    base_id: u32,
    end_id: u32,
    side_prefix: &str,
) {
    let pane = engine.pane(side);
    let pl = layout.pane(side);
    let is_active = engine.active == side;
    let max_slots = (end_id - base_id + 1) as usize;
    let count = pl.visible_rows.min(max_slots);

    for row_i in 0..count {
        let entry_idx = pane.scroll + row_i;
        let Some(entry) = pane.entries.get(entry_idx) else {
            break;
        };
        let rect = pl.row_rect(row_i);
        let is_cursor = entry_idx == pane.cursor;
        let is_marked = !entry.is_parent && pane.is_marked(&entry.name);

        let mut st =
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE | CAP_TOGGLE;
        if is_cursor {
            st |= ST_SELECTED;
            if is_active && !engine.filter_focused {
                st |= ST_FOCUSED;
            }
        }
        if is_marked {
            st |= ST_CHECKED;
        }

        let label = format!("{side_prefix}: {}", truncate_right(&entry.name, 48));
        let mut val = if entry.is_parent {
            String::from("UP")
        } else if entry.is_dir {
            String::from("DIR")
        } else if !entry.ext().is_empty() {
            format!("{} ({})", format_size(entry.size), entry.ext().to_ascii_uppercase())
        } else {
            format_size(entry.size)
        };
        if is_marked {
            val.push_str(" [marked]");
        }

        tree.push_child(
            base_id + row_i as u32,
            parent_list_id,
            Role::ListItem,
            st,
            rect,
            &label,
            &val,
        );
    }
}

fn pane_footer_semantic_value(pane: &crate::engine::PaneState) -> String {
    let summary = pane_summary_text(pane);
    if let Some(free) = pane.free_bytes {
        format!("{summary} | Free {}", format_size(free))
    } else {
        summary
    }
}

fn compact_lines(lines: &[String], start: usize, max_lines: usize) -> String {
    let mut out = String::new();
    for line in lines.iter().skip(start).take(max_lines) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(" | ");
        }
        out.push_str(t);
        if out.len() >= 96 {
            break;
        }
    }
    if out.is_empty() {
        String::from("(empty)")
    } else {
        out
    }
}

// ============================================================================
// Host Unit Tests for Semantic Control v3, Bounded Log v1 & Schema Sync
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine::MemoryFs,
        layout::{HEIGHT, WIDTH},
    };
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        CAP_COMMAND, CAP_SET_VALUE, SCHEMA_JSON_MAX,
    };

    const WIN_W: i32 = WIDTH as i32;
    const WIN_H: i32 = HEIGHT as i32;

    #[test]
    fn semantic_tree_valid_in_default_and_alternate_states() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        let mut layout = AppLayout::compute(true);
        engine.init_and_seed(&mut fs, layout.left.visible_rows);

        // 1. Default state (preview open, Left pane active, README.md selected)
        let tree = build_semantic_tree(&engine, &layout);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree.find(NODE_PANE_LEFT).unwrap().value, WORKSPACE_DIR);
        assert_eq!(tree.find(NODE_PANE_RIGHT).unwrap().value, HOME_DIR);
        assert!(tree.find(NODE_PREVIEW_ITEM_META).unwrap().value.contains("README.md"));
        assert!(tree
            .find(NODE_PREVIEW_CONTENT)
            .unwrap()
            .value
            .contains("DualPane Commander"));
        assert!(!tree.find(NODE_STATUS).unwrap().value.is_empty());

        // 2. Preview collapsed (expanded 17-row dual panes)
        let mut effects = SemanticSideEffects::default();
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_CHK_PREVIEW,
                SemanticAction::Toggle,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert!(!engine.preview_open);
        assert!(effects.persist);
        let tree_collapsed = build_semantic_tree(&engine, &layout);
        tree_collapsed.assert_valid_v3(WIN_W, WIN_H);
        assert!(tree_collapsed.find(NODE_PREVIEW_CONTENT).is_none());

        // 3. Re-enable preview + switch to Hex mode
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_CHK_PREVIEW,
                SemanticAction::Toggle,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_PREVIEW_HEX_MODE,
                SemanticAction::Select,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        let tree_hex = build_semantic_tree(&engine, &layout);
        tree_hex.assert_valid_v3(WIN_W, WIN_H);
        assert!(tree_hex.find(NODE_PREVIEW_CONTENT).unwrap().value.contains("000000:"));

        // 4. Filter active + clear button visible
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_FILTER_BOX,
                SemanticAction::SetValue("config"),
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        let tree_filtered = build_semantic_tree(&engine, &layout);
        tree_filtered.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree_filtered.find(NODE_FILTER_BOX).unwrap().value, "config");
        assert!(tree_filtered.find(NODE_FILTER_CLEAR).is_some());
    }

    #[test]
    fn semantic_tree_valid_across_all_modals_and_actions() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        let mut layout = AppLayout::compute(true);
        engine.init_and_seed(&mut fs, layout.left.visible_rows);
        let mut effects = SemanticSideEffects::default();

        // F3 Viewer modal
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_FKEY_VIEW,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        let viewer_tree = build_semantic_tree(&engine, &layout);
        viewer_tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(viewer_tree.find(NODE_VIEWER_BODY).unwrap().value.contains("DualPane"));
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_VIEWER_BODY,
                SemanticAction::Scroll("down"),
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_VIEWER_HEX,
                SemanticAction::Select,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_VIEWER_CLOSE,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert!(matches!(engine.modal, ModalState::None));

        // F4 Editor modal + SetValue + Save
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_FKEY_EDIT,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        let editor_tree = build_semantic_tree(&engine, &layout);
        editor_tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_EDITOR_BODY,
                SemanticAction::SetValue("# Updated via Semantic UI\nLine 2"),
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_EDITOR_BODY,
                SemanticAction::Scroll("up"),
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_EDITOR_SAVE,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        let saved = fs
            .read_file("/home/.appdata/dualpane/workspace/README.md", 1024)
            .unwrap();
        assert_eq!(saved, b"# Updated via Semantic UI\nLine 2");

        // F7 MkDir input modal + SetValue + Confirm
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_FKEY_MKDIR,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        let input_tree = build_semantic_tree(&engine, &layout);
        input_tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_DIALOG_INPUT,
                SemanticAction::SetValue("semantic_dir"),
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_DIALOG_OK,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert!(fs.exists("/home/.appdata/dualpane/workspace/semantic_dir"));

        // F8 Delete modal on newly created semantic_dir
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_FKEY_DELETE,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        let del_tree = build_semantic_tree(&engine, &layout);
        del_tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_DELETE_OK,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert!(!fs.exists("/home/.appdata/dualpane/workspace/semantic_dir"));
    }

    #[test]
    fn semantic_act_handles_all_verbs_and_unknown_node_id() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        let mut layout = AppLayout::compute(true);
        engine.init_and_seed(&mut fs, layout.left.visible_rows);
        let mut effects = SemanticSideEffects::default();

        // Invoke: Swap Panes
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_BTN_SWAP,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.left.cwd, HOME_DIR);
        assert_eq!(engine.right.cwd, WORKSPACE_DIR);

        // Select: Switch to Right Pane
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_PANE_RIGHT,
                SemanticAction::Select,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.active, PaneSide::Right);

        // Toggle: Show Hidden Files
        assert!(!engine.show_hidden);
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_CHK_HIDDEN,
                SemanticAction::Toggle,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert!(engine.show_hidden);

        // SetValue: Filter Active Pane
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_FILTER_BOX,
                SemanticAction::SetValue("todo"),
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.active_pane().filter, "todo");
        assert_eq!(engine.preview.name, "todo.txt");

        // Focus: Focus Left Pane
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_PANE_LEFT,
                SemanticAction::Focus,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.active, PaneSide::Left);

        // Scroll & Adjust on Pane ScrollArea
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_LEFT_LIST,
                SemanticAction::Scroll("down"),
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_LEFT_LIST,
                SemanticAction::Adjust("+1"),
                &mut effects
            ),
            SemanticOutcome::Ok
        );

        // Toggle on a visible list item marks it
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_RIGHT_ROW_BASE + 1, // todo.txt (row 0 is `..`)
                SemanticAction::Toggle,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert!(engine.right.is_marked("todo.txt"));

        // Unsupported action on read-only status node
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_STATUS,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Unsupported
        );

        // Unknown node ID must return NotFound
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                999_999,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn semantic_navigation_copy_path_and_fingerprint_stability() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        let mut layout = AppLayout::compute(true);
        engine.init_and_seed(&mut fs, layout.left.visible_rows);
        let mut effects = SemanticSideEffects::default();

        let t1 = build_semantic_tree(&engine, &layout);
        let t2 = build_semantic_tree(&engine, &layout);
        assert_eq!(t1.fingerprint(), t2.fingerprint());
        assert!(t1.len() >= 30 && t1.len() <= app_semantic::MAX_NODES);
        assert_eq!(t1.find(NODE_LEFT_ROW_BASE).unwrap().parent_id, NODE_LEFT_LIST);
        assert_eq!(t1.find(NODE_RIGHT_ROW_BASE).unwrap().parent_id, NODE_RIGHT_LIST);

        // Copy Path queues clipboard side effect
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_PREVIEW_COPY_PATH,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            effects.copy_clipboard.as_ref().map(|(p, _)| p.as_str()),
            Some("/home/.appdata/dualpane/workspace/README.md")
        );

        // Docs bookmark tab navigates active pane to WORKSPACE_DOCS_DIR
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_TAB_DOCS,
                SemanticAction::Select,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.left.cwd, WORKSPACE_DOCS_DIR);
        let t3 = build_semantic_tree(&engine, &layout);
        t3.assert_valid_v3(WIN_W, WIN_H);
        assert_ne!(t1.fingerprint(), t3.fingerprint());

        // Parent button returns to WORKSPACE_DIR
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_LEFT_UP,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.left.cwd, WORKSPACE_DIR);

        // Invoke on "docs" row enters docs directory directly
        let docs_row = engine.left.entries.iter().position(|e| e.name == "docs").unwrap();
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NODE_LEFT_ROW_BASE + docs_row as u32,
                SemanticAction::Invoke,
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.left.cwd, WORKSPACE_DOCS_DIR);
    }

    #[test]
    fn semantic_v3_commands_cover_all_dualpane_features() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        let mut layout = AppLayout::compute(true);
        engine.init_and_seed(&mut fs, layout.left.visible_rows);
        let mut effects = SemanticSideEffects::default();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                &mut layout,
                NID_APP_CTL,
                SemanticAction::SetValue("pane right"),
                &mut effects
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.active, PaneSide::Right);

        for cmd in [
            "pane left",
            "cd docs",
            "cd ..",
            "select README.md",
            "mark README.md",
            "mark clear",
            "mark all",
            "mark clear",
            "filter config",
            "filter clear",
            "sort size desc",
            "sort name asc",
            "hidden on",
            "hidden off",
            "preview hex",
            "preview text",
            "preview off",
            "preview on",
            "scroll down",
            "scroll top",
            "refresh",
            "copy_path",
            "mkdir sem_box",
            "write sem_box/hello.txt content=\"Hello Semantic v3\"",
            "copy src=sem_box/hello.txt dst=/home/copied_hello.txt",
            "move src=/home/copied_hello.txt dst=/home/moved_hello.txt",
            "rename renamed_hello.txt src=/home/moved_hello.txt",
            "delete /home/renamed_hello.txt",
            "delete sem_box",
            "view README.md",
            "scroll down",
            "modal close",
            "edit README.md",
            "modal cancel",
            "swap",
            "sync",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(
                    &mut engine,
                    &mut fs,
                    &mut layout,
                    NID_APP_CTL,
                    SemanticAction::Command(cmd),
                    &mut effects
                ),
                SemanticOutcome::Ok,
                "command failed: {cmd}"
            );
        }

        // Protected deletion & malformed commands must return Unsupported cleanly
        for bad in ["", "unknown_cmd", "delete /home", "mkdir ../evil", "sort color", "pane middle"] {
            assert_eq!(
                handle_semantic_act(
                    &mut engine,
                    &mut fs,
                    &mut layout,
                    NID_APP_CTL,
                    SemanticAction::Command(bad),
                    &mut effects
                ),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }

        build_semantic_tree(&engine, &layout).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_lifecycle() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        let mut layout = AppLayout::compute(true);
        engine.init_and_seed(&mut fs, layout.left.visible_rows);
        assert_eq!(
            engine.sem_log.entries().first().map(|e| e.verb.as_str()),
            Some("app.start")
        );

        let tree = build_semantic_tree(&engine, &layout);
        let ctl = tree.find(NID_APP_CTL).unwrap();
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "DualPane Control");
        assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);

        let mut effects = SemanticSideEffects::default();
        let mut logger = core::mem::replace(&mut engine.sem_log, SemanticLogger::new("dualpane"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            19,
            Some(SemanticAction::SetValue("mkdir log_dir")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut engine, &mut fs, &mut layout, nid, act, &mut effects),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "DualPane Control");

        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut engine.sem_log);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let mut fs = MemoryFs::with_starter_tree();
        let mut engine = CommanderEngine::new();
        let layout = AppLayout::compute(true);
        engine.init_and_seed(&mut fs, layout.left.visible_rows);

        let json = schema_json(&engine, &layout);
        assert!(json.len() <= SCHEMA_JSON_MAX);
        assert!(json.contains("\"app_id\":\"dualpane\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing command verb {}", cmd.verb);
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in dualpane/semantic.schema.json must match schema_json()"
        );
    }
}
