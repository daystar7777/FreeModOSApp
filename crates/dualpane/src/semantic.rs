//! OS-Native Semantic UI tree builder and direct `OP_SEMANTIC_ACT` router for DualPane Commander.
//!
//! Pure `no_std + alloc` (zero float) so all semantic invariants and direct action handlers
//! are verified on both host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_CHECKED, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;

use crate::{
    engine::{
        format_size, pane_summary_text, truncate_right, CommanderEngine, FsBackend, ModalState,
        PreviewMode, StatusKind, APPS_DIR, HOME_DIR, WORKSPACE_DIR, WORKSPACE_DOCS_DIR,
    },
    layout::{
        dialog_modal_layout, editor_modal_layout, viewer_modal_layout, AppLayout, PaneSide,
        SortColumn,
    },
};

// ============================================================================
// Stable Semantic Node ID Constants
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

// Status & summary readouts (120..139)
pub const NODE_STATUS: u32 = 120;
pub const NODE_LEFT_SUMMARY: u32 = 121;
pub const NODE_RIGHT_SUMMARY: u32 = 122;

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

/// Side effects requested by `handle_semantic_act` for the bare-metal event loop to execute.
#[derive(Debug, Default)]
pub struct SemanticSideEffects {
    pub persist: bool,
    pub copy_clipboard: Option<(String, &'static str)>,
}

/// Build a deterministic, bounded OS-native semantic tree matching the exact painted layout.
pub fn build_semantic_tree(engine: &CommanderEngine, layout: &AppLayout) -> SemanticTree {
    let mut tree = SemanticTree::new();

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

    // 7. Visible entries in Left and Right panes
    push_pane_rows(
        &mut tree,
        engine,
        PaneSide::Left,
        layout,
        NODE_LEFT_ROW_BASE,
        NODE_LEFT_ROW_END,
        "Left",
    );
    push_pane_rows(
        &mut tree,
        engine,
        PaneSide::Right,
        layout,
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

/// Dispatch a direct semantic action (`OP_SEMANTIC_ACT`) against the engine and layout.
pub fn handle_semantic_act<F: FsBackend>(
    engine: &mut CommanderEngine,
    fs: &mut F,
    layout: &mut AppLayout,
    node_id: u32,
    action: SemanticAction<'_>,
    effects: &mut SemanticSideEffects,
) -> SemanticOutcome {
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
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
    if selected {
        st |= ST_SELECTED;
    }
    if focused {
        st |= ST_FOCUSED;
    }
    tree.push(id, Role::Tab, st, rect, label, cwd);
}

fn push_pane_rows(
    tree: &mut SemanticTree,
    engine: &CommanderEngine,
    side: PaneSide,
    layout: &AppLayout,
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

        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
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

        tree.push(base_id + row_i as u32, Role::ListItem, st, rect, &label, &val);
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
// Host Unit Tests for Semantic Tree Invariants & Direct OP_SEMANTIC_ACT
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine::MemoryFs,
        layout::{HEIGHT, WIDTH},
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
        tree.assert_valid(WIN_W, WIN_H);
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
        tree_collapsed.assert_valid(WIN_W, WIN_H);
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
        tree_hex.assert_valid(WIN_W, WIN_H);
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
        tree_filtered.assert_valid(WIN_W, WIN_H);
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
        viewer_tree.assert_valid(WIN_W, WIN_H);
        assert!(viewer_tree.find(NODE_VIEWER_BODY).unwrap().value.contains("DualPane"));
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
        editor_tree.assert_valid(WIN_W, WIN_H);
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
        input_tree.assert_valid(WIN_W, WIN_H);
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
        del_tree.assert_valid(WIN_W, WIN_H);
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
        t3.assert_valid(WIN_W, WIN_H);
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
}
