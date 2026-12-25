//! Pure host-testable OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT`
//! dispatcher for SnipBox.
//!
//! Compiles on BOTH macOS host (`cargo test`) and bare-metal FreeModOS
//! (`x86_64-unknown-none`). Uses the exact window-local `Rect` geometry painted
//! by `render.rs`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{sanitize_utf8, SemanticAction, SemanticOutcome, SemanticTree, VALUE_MAX};
use gui_core::Rect;

use crate::engine::{extract_variables, AppState, Category, FilterCategory, FocusTarget, StatusKind};
use crate::layout::{self, MAX_VISIBLE_VARS, SIDEBAR_ROWS};

// --- Stable, Readable Node ID Ranges ---
// 10..29  : Tabs / filter & editor category navigation
// 30..59  : Toolbar, sidebar, expand, and editor action buttons / toggles
// 60..79  : Textboxes / variable & editor fields
// 80..119 : Snippet list container and visible list items
// 120..139: Readable outputs, live expanded result, stats, and status bar

pub const NID_TAB_ALL: u32 = 10;
pub const NID_TAB_AI: u32 = 11;
pub const NID_TAB_SHELL: u32 = 12;
pub const NID_TAB_EMAIL: u32 = 13;
pub const NID_TAB_CODE: u32 = 14;
pub const NID_TAB_PINNED: u32 = 15;

pub const NID_EDIT_CAT_BASE: u32 = 20; // 20..23: AI, Shell, Email, Code

pub const NID_BTN_NEW: u32 = 30;
pub const NID_BTN_EDIT_TOGGLE: u32 = 31;
pub const NID_BTN_SEARCH_CLEAR: u32 = 32;
pub const NID_BTN_SORT: u32 = 33;
pub const NID_BTN_PAGE_PREV: u32 = 34;
pub const NID_BTN_PAGE_NEXT: u32 = 35;

pub const NID_CHK_PIN: u32 = 40;
pub const NID_BTN_DUPLICATE: u32 = 41;
pub const NID_BTN_DELETE: u32 = 42;
pub const NID_BTN_COPY_EXPANDED: u32 = 43;
pub const NID_BTN_PASTE_CLIP: u32 = 44;
pub const NID_BTN_RESET_VARS: u32 = 45;
pub const NID_BTN_COPY_RAW: u32 = 46;
pub const NID_BTN_EXPORT_TXT: u32 = 47;

pub const NID_BTN_EDIT_CANCEL: u32 = 50;
pub const NID_BTN_EDIT_SAVE: u32 = 51;
pub const NID_BTN_EDIT_INSERT_VAR: u32 = 52;

pub const NID_INPUT_SEARCH: u32 = 60;
pub const NID_INPUT_VAR_BASE: u32 = 61; // 61..64: up to 4 visible live variables

pub const NID_EDIT_TITLE: u32 = 70;
pub const NID_EDIT_TRIGGER: u32 = 71;
pub const NID_EDIT_TAGS: u32 = 72;
pub const NID_EDIT_BODY: u32 = 73;

pub const NID_LIST_SNIPPETS: u32 = 80;
pub const NID_SNIPPET_ROW_BASE: u32 = 81; // 81..86: up to 6 visible rows
pub const NID_LIST_EMPTY: u32 = 89;

pub const NID_SELECTED_HEADING: u32 = 120;
pub const NID_SELECTED_META: u32 = 121;
pub const NID_VARS_SUMMARY: u32 = 122;
pub const NID_TEMPLATE_SOURCE: u32 = 123;
pub const NID_OUTPUT_STATS: u32 = 124;
pub const NID_EXPANDED_OUTPUT: u32 = 125;
pub const NID_EXPANDED_OUTPUT_CONT: u32 = 126;

pub const NID_EDIT_HEADING: u32 = 128;
pub const NID_EDIT_DETECTED_VARS: u32 = 129;

pub const NID_STATUS: u32 = 130;

/// Platform side-effects requested by a semantic action so bare-metal `main.rs`
/// can perform clipboard/filesystem I/O after `dispatch_semantic_act` releases `&mut client`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticSideEffect {
    None,
    Persist,
    CopyExpanded,
    CopyRaw,
    PasteClipboard,
    ExportTxt,
}

fn filter_tab_id(tab: FilterCategory) -> u32 {
    match tab {
        FilterCategory::All => NID_TAB_ALL,
        FilterCategory::Ai => NID_TAB_AI,
        FilterCategory::Shell => NID_TAB_SHELL,
        FilterCategory::Email => NID_TAB_EMAIL,
        FilterCategory::Code => NID_TAB_CODE,
        FilterCategory::Favorites => NID_TAB_PINNED,
    }
}

fn tab_from_id(id: u32) -> Option<FilterCategory> {
    match id {
        NID_TAB_ALL => Some(FilterCategory::All),
        NID_TAB_AI => Some(FilterCategory::Ai),
        NID_TAB_SHELL => Some(FilterCategory::Shell),
        NID_TAB_EMAIL => Some(FilterCategory::Email),
        NID_TAB_CODE => Some(FilterCategory::Code),
        NID_TAB_PINNED => Some(FilterCategory::Favorites),
        _ => None,
    }
}

/// Splits a sanitized string into up to two `VALUE_MAX`-byte UTF-8 chunks so an LLM
/// reading `fmos-bus ui-tree` can read full expanded snippets without Vision screenshots.
fn split_output_chunks(text: &str) -> (String, String) {
    let first = sanitize_utf8(text, VALUE_MAX);
    // Find byte offset after the characters consumed by `first` in normalized stream.
    let mut normalized = String::new();
    for ch in text.chars() {
        let mapped = match ch {
            '\n' | '\r' | '\t' => ' ',
            c if (c as u32) < 0x20 || (c as u32) == 0x7F => continue,
            c => c,
        };
        normalized.push(mapped);
    }
    if normalized.len() <= first.len() {
        return (first, String::new());
    }
    let rest = normalized[first.len()..].trim_start();
    let second = sanitize_utf8(rest, VALUE_MAX);
    (first, second)
}

/// Builds a deterministic, bounded `SemanticTree` reflecting the exact UI painted for `state`.
pub fn build_semantic_tree(state: &AppState, clipboard_hint: Option<&str>) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar: Search, Clear Search, Category Filter Tabs, + New, Edit/Preview.
    let sr = layout::search_rect();
    let search_input_rect = if state.search.is_empty() {
        sr
    } else {
        let cr = layout::search_clear_rect();
        Rect::new(sr.left, sr.top, (cr.left - 2).max(sr.left + 10), sr.bottom)
    };
    tree.textbox(
        NID_INPUT_SEARCH,
        search_input_rect,
        "Search Snippets",
        &state.search,
        state.focus == FocusTarget::Search,
    );
    if !state.search.is_empty() {
        tree.button(
            NID_BTN_SEARCH_CLEAR,
            layout::search_clear_rect(),
            "Clear Search",
            true,
            false,
        );
    }

    for (i, &tab) in FilterCategory::TABS.iter().enumerate() {
        let count = state.count_for_filter(tab);
        let label = format!("Filter: {} ({})", tab.label(), count);
        tree.tab(
            filter_tab_id(tab),
            layout::filter_tab_rect(i),
            &label,
            state.filter == tab,
            false,
        );
    }

    let is_editing = state.editor.is_some();
    tree.button(
        NID_BTN_NEW,
        layout::btn_new_rect(),
        "+ New Snippet",
        true,
        false,
    );
    tree.button(
        NID_BTN_EDIT_TOGGLE,
        layout::btn_edit_toggle_rect(),
        if is_editing { "Preview Mode" } else { "Edit Snippet" },
        is_editing || state.selected_snippet().is_some(),
        is_editing,
    );

    // 2. Left Sidebar: Sort toggle, List container, Visible Snippet Rows, Pager buttons.
    let sort_label = format!("Sort: {}", state.sort.label());
    tree.button(NID_BTN_SORT, layout::sort_toggle_rect(), &sort_label, true, false);

    let ids = state.filtered_ids();
    let total = ids.len();
    let visible_rows = total.saturating_sub(state.list_scroll).min(SIDEBAR_ROWS);
    let list_summary = if total == 0 {
        String::from("0 matching snippets")
    } else {
        let start = state.list_scroll + 1;
        let end = (state.list_scroll + SIDEBAR_ROWS).min(total);
        format!("{}-{} of {} snippets", start, end, total)
    };
    tree.list(
        NID_LIST_SNIPPETS,
        layout::sidebar_panel_rect(),
        "Snippets List",
        &list_summary,
    );

    if visible_rows == 0 {
        let panel = layout::sidebar_panel_rect();
        tree.label(
            NID_LIST_EMPTY,
            Rect::from_xywh(panel.left + 14, panel.top + 56, panel.width() - 28, 44),
            "No matching snippets",
        );
    } else {
        for slot in 0..visible_rows {
            let Some(&id) = ids.get(state.list_scroll + slot) else {
                break;
            };
            let Some(snip) = state.snippets.iter().find(|s| s.id == id) else {
                continue;
            };
            let vcount = extract_variables(&snip.body).len();
            let row_label = format!("{} ({})", snip.title, snip.trigger);
            let row_val = format!(
                "{}{} · {}v · {}x",
                if snip.favorite { "Pinned · " } else { "" },
                snip.category.label(),
                vcount,
                snip.use_count
            );
            tree.list_item(
                NID_SNIPPET_ROW_BASE + (slot as u32),
                layout::snippet_row_rect(slot),
                &row_label,
                &row_val,
                snip.id == state.selected_id,
            );
        }
    }

    let can_prev = state.list_scroll > 0;
    let can_next = state.list_scroll + SIDEBAR_ROWS < total;
    tree.button(
        NID_BTN_PAGE_PREV,
        layout::page_prev_rect(),
        "Previous Page",
        can_prev,
        false,
    );
    tree.button(
        NID_BTN_PAGE_NEXT,
        layout::page_next_rect(),
        "Next Page",
        can_next,
        false,
    );

    // 3. Right Workspace: Editor Mode OR Expand & Copy Mode.
    if let Some(ed) = state.editor.as_ref() {
        let ws = layout::workspace_rect();
        tree.heading(
            NID_EDIT_HEADING,
            Rect::from_xywh(ws.left + 14, ws.top + 12, 300, 24),
            if ed.editing_id.is_some() {
                "Edit Snippet Template"
            } else {
                "Create New Snippet"
            },
        );
        tree.button(
            NID_BTN_EDIT_CANCEL,
            layout::edit_cancel_rect(),
            "Cancel Edit",
            true,
            false,
        );
        tree.button(
            NID_BTN_EDIT_SAVE,
            layout::edit_save_rect(),
            "Save Snippet",
            true,
            false,
        );
        tree.textbox(
            NID_EDIT_TITLE,
            layout::edit_title_rect(),
            "Snippet Title",
            &ed.title,
            state.focus == FocusTarget::EditTitle,
        );
        tree.textbox(
            NID_EDIT_TRIGGER,
            layout::edit_trigger_rect(),
            "Trigger Keyword",
            &ed.trigger,
            state.focus == FocusTarget::EditTrigger,
        );
        for (i, &cat) in Category::ALL.iter().enumerate() {
            let cat_label = format!("Category: {}", cat.label());
            tree.tab(
                NID_EDIT_CAT_BASE + (i as u32),
                layout::edit_cat_rect(i),
                &cat_label,
                ed.category == cat,
                false,
            );
        }
        tree.textbox(
            NID_EDIT_TAGS,
            layout::edit_tags_rect(),
            "Snippet Tags",
            &ed.tags_text,
            state.focus == FocusTarget::EditTags,
        );
        tree.button(
            NID_BTN_EDIT_INSERT_VAR,
            layout::edit_insert_var_rect(),
            "Insert Variable",
            true,
            false,
        );
        tree.textbox(
            NID_EDIT_BODY,
            layout::edit_body_rect(),
            "Template Body",
            &ed.body,
            state.focus == FocusTarget::EditBody,
        );
        let detected = extract_variables(&ed.body);
        let det_val = if detected.is_empty() {
            String::from("None")
        } else {
            let names: Vec<String> = detected
                .iter()
                .map(|v| {
                    if v.default_val.is_empty() {
                        format!("{{{{{}}}}}", v.name)
                    } else {
                        format!("{{{{{}={}}}}}", v.name, v.default_val)
                    }
                })
                .collect();
            names.join(", ")
        };
        tree.label_val(
            NID_EDIT_DETECTED_VARS,
            Rect::from_xywh(282, 472, 514, 42),
            "Detected Variables",
            &det_val,
        );
    } else if let Some(snip) = state.selected_snippet() {
        // Header card: heading, metadata, and actions.
        let hc = layout::header_card_rect();
        let pin_r = layout::btn_pin_rect();
        tree.heading(
            NID_SELECTED_HEADING,
            Rect::new(hc.left + 14, hc.top + 8, pin_r.left - 8, hc.top + 31),
            &snip.title,
        );
        let mut tag_str = String::new();
        for (i, t) in snip.tags.iter().take(4).enumerate() {
            if i > 0 {
                tag_str.push(' ');
            }
            tag_str.push('#');
            tag_str.push_str(t);
        }
        let meta_val = if tag_str.is_empty() {
            format!("{} · {} · {} uses", snip.trigger, snip.category.label(), snip.use_count)
        } else {
            format!(
                "{} · {} · {} · {} uses",
                snip.trigger,
                snip.category.label(),
                tag_str,
                snip.use_count
            )
        };
        tree.label_val(
            NID_SELECTED_META,
            Rect::new(hc.left + 14, hc.top + 34, pin_r.left - 8, hc.bottom - 5),
            "Selected Snippet",
            &meta_val,
        );

        tree.checkbox(
            NID_CHK_PIN,
            layout::btn_pin_rect(),
            "Pin Snippet",
            snip.favorite,
            true,
        );
        tree.button(
            NID_BTN_DUPLICATE,
            layout::btn_dup_rect(),
            "Duplicate Snippet",
            true,
            false,
        );
        tree.button(
            NID_BTN_DELETE,
            layout::btn_del_rect(),
            "Delete Snippet",
            state.snippets.len() > 1,
            false,
        );
        tree.button(
            NID_BTN_COPY_EXPANDED,
            layout::btn_copy_expanded_rect(),
            "Copy Result",
            true,
            false,
        );

        // Live variables card.
        let (expanded, _, stats) = state.expand_selected(clipboard_hint);
        let vc = layout::vars_card_rect();
        let vars_val = if state.var_specs.is_empty() {
            String::from("Static snippet (0 variables)")
        } else {
            format!("{}/{} filled", stats.vars_filled, stats.vars_total)
        };
        tree.label_val(
            NID_VARS_SUMMARY,
            Rect::from_xywh(vc.left + 12, vc.top + 5, 320, 20),
            "Live Variables",
            &vars_val,
        );
        tree.button(
            NID_BTN_PASTE_CLIP,
            layout::btn_paste_clip_rect(),
            "Paste Clipboard",
            true,
            false,
        );
        tree.button(
            NID_BTN_RESET_VARS,
            layout::btn_reset_vars_rect(),
            "Reset Variables",
            !state.var_specs.is_empty(),
            false,
        );

        let var_count = state.var_specs.len().min(MAX_VISIBLE_VARS);
        for i in 0..var_count {
            let spec = &state.var_specs[i];
            let val = state.var_values.get(i).map(|s| s.as_str()).unwrap_or("");
            let label = format!("Variable: {}", spec.name);
            tree.textbox(
                NID_INPUT_VAR_BASE + (i as u32),
                layout::var_field_rect(i),
                &label,
                val,
                state.focus == FocusTarget::VarInput(i),
            );
        }

        // Template source card.
        tree.button(
            NID_BTN_COPY_RAW,
            layout::btn_copy_raw_rect(),
            "Copy Raw Template",
            true,
            false,
        );
        tree.document(
            NID_TEMPLATE_SOURCE,
            layout::template_body_rect(),
            "Template Source",
            &snip.body,
            false,
        );

        // Live expanded output card.
        let pc = layout::preview_card_rect();
        let stats_val = format!(
            "{} chars, {} words, {} lines",
            stats.chars, stats.words, stats.lines
        );
        tree.label_val(
            NID_OUTPUT_STATS,
            Rect::from_xywh(pc.left + 12, pc.top + 5, 390, 20),
            "Output Stats",
            &stats_val,
        );
        tree.button(
            NID_BTN_EXPORT_TXT,
            layout::btn_export_txt_rect(),
            "Save .txt",
            true,
            false,
        );

        let pb = layout::preview_body_rect();
        let (out_first, out_second) = split_output_chunks(&expanded);
        tree.document(
            NID_EXPANDED_OUTPUT,
            pb,
            "Live Expanded Output",
            &out_first,
            false,
        );
        if !out_second.is_empty() {
            tree.label_val(
                NID_EXPANDED_OUTPUT_CONT,
                Rect::new(pb.left + 4, pb.top + pb.height() / 2, pb.right - 4, pb.bottom - 4),
                "Expanded Output (cont)",
                &out_second,
            );
        }
    }

    // 4. Status bar readout (always visible).
    tree.label_val(NID_STATUS, layout::status_bar_rect(), "Status", &state.status);

    tree
}

/// Pure semantic action handler returning both the `SemanticOutcome` and any platform
/// side-effect (clipboard / persistence / export) to perform in `main.rs`.
pub fn handle_semantic_act_with_effect(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    // 1. Always-present filter tabs (10..15).
    if let Some(tab) = tab_from_id(node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_filter(tab);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    // 2. Always-present toolbar & sidebar controls.
    match node_id {
        NID_INPUT_SEARCH => {
            return match action {
                SemanticAction::SetValue(text) => {
                    state.set_search(text);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus = FocusTarget::Search;
                    state.set_status(
                        StatusKind::Info,
                        String::from("Search focused · Type :trigger, title, or #tag (Esc to clear)"),
                    );
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NID_BTN_SEARCH_CLEAR => {
            if state.search.is_empty() {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            return match action {
                SemanticAction::Invoke => {
                    state.set_search("");
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NID_BTN_NEW => {
            return match action {
                SemanticAction::Invoke => {
                    state.start_new_editor();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NID_BTN_EDIT_TOGGLE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    if state.editor.is_some() {
                        state.cancel_editor();
                    } else {
                        state.start_edit_selected();
                    }
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NID_BTN_SORT => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.cycle_sort();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NID_BTN_PAGE_PREV => {
            let can_prev = state.list_scroll > 0;
            return match action {
                SemanticAction::Invoke => {
                    if can_prev {
                        state.scroll_list(-(SIDEBAR_ROWS as i32), SIDEBAR_ROWS);
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NID_BTN_PAGE_NEXT => {
            let can_next = state.list_scroll + SIDEBAR_ROWS < state.filtered_ids().len();
            return match action {
                SemanticAction::Invoke => {
                    if can_next {
                        state.scroll_list(SIDEBAR_ROWS as i32, SIDEBAR_ROWS);
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        _ => {}
    }

    // 3. Visible snippet list items (81..86).
    if (NID_SNIPPET_ROW_BASE..NID_SNIPPET_ROW_BASE + (SIDEBAR_ROWS as u32)).contains(&node_id) {
        let slot = (node_id - NID_SNIPPET_ROW_BASE) as usize;
        let ids = state.filtered_ids();
        let Some(&id) = ids.get(state.list_scroll + slot) else {
            return (SemanticOutcome::NotFound, SemanticSideEffect::None);
        };
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.select_snippet(id, true);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    // 4. Mode-specific controls: Editor Mode vs Expand Mode.
    if state.editor.is_some() {
        if (NID_EDIT_CAT_BASE..NID_EDIT_CAT_BASE + (Category::ALL.len() as u32)).contains(&node_id)
        {
            let idx = (node_id - NID_EDIT_CAT_BASE) as usize;
            let cat = Category::ALL[idx];
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    if let Some(ed) = state.editor.as_mut() {
                        ed.category = cat;
                    }
                    state.set_status(
                        StatusKind::Info,
                        format!("Editor category set to {}", cat.label()),
                    );
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        return match node_id {
            NID_BTN_EDIT_CANCEL => match action {
                SemanticAction::Invoke => {
                    state.cancel_editor();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            },
            NID_BTN_EDIT_SAVE => match action {
                SemanticAction::Invoke => {
                    if state.save_editor() {
                        (SemanticOutcome::Ok, SemanticSideEffect::Persist)
                    } else {
                        // Status already explains why validation failed (e.g. empty title).
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            },
            NID_BTN_EDIT_INSERT_VAR => match action {
                SemanticAction::Invoke => {
                    state.insert_var_placeholder_in_editor();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            },
            NID_EDIT_TITLE => match action {
                SemanticAction::SetValue(text) => {
                    let clean: String = text.chars().filter(|c| !c.is_control()).take(48).collect();
                    if let Some(ed) = state.editor.as_mut() {
                        ed.title = clean;
                    }
                    state.focus = FocusTarget::EditTitle;
                    state.set_status(StatusKind::Info, String::from("Updated snippet title"));
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus = FocusTarget::EditTitle;
                    state.set_status(StatusKind::Info, String::from("Editing snippet title"));
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            },
            NID_EDIT_TRIGGER => match action {
                SemanticAction::SetValue(text) => {
                    let clean: String = text
                        .chars()
                        .filter(|c| !c.is_control() && *c != ' ')
                        .take(20)
                        .collect();
                    if let Some(ed) = state.editor.as_mut() {
                        ed.trigger = clean;
                    }
                    state.focus = FocusTarget::EditTrigger;
                    state.set_status(StatusKind::Info, String::from("Updated trigger keyword"));
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus = FocusTarget::EditTrigger;
                    state.set_status(StatusKind::Info, String::from("Editing trigger keyword"));
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            },
            NID_EDIT_TAGS => match action {
                SemanticAction::SetValue(text) => {
                    let clean: String = text.chars().filter(|c| !c.is_control()).take(64).collect();
                    if let Some(ed) = state.editor.as_mut() {
                        ed.tags_text = clean;
                    }
                    state.focus = FocusTarget::EditTags;
                    state.set_status(StatusKind::Info, String::from("Updated snippet tags"));
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus = FocusTarget::EditTags;
                    state.set_status(StatusKind::Info, String::from("Editing snippet tags"));
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            },
            NID_EDIT_BODY => match action {
                SemanticAction::SetValue(text) => {
                    let clean: String = text
                        .chars()
                        .filter(|c| !c.is_control() || *c == '\n')
                        .take(1200)
                        .collect();
                    if let Some(ed) = state.editor.as_mut() {
                        ed.body = clean;
                    }
                    state.focus = FocusTarget::EditBody;
                    state.set_status(StatusKind::Info, String::from("Updated template body"));
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus = FocusTarget::EditBody;
                    state.set_status(StatusKind::Info, String::from("Editing template body"));
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            },
            _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
        };
    }

    // Expand Mode (requires a selected snippet).
    if state.selected_snippet().is_none() {
        return (SemanticOutcome::NotFound, SemanticSideEffect::None);
    }

    if (NID_INPUT_VAR_BASE..NID_INPUT_VAR_BASE + (MAX_VISIBLE_VARS as u32)).contains(&node_id) {
        let idx = (node_id - NID_INPUT_VAR_BASE) as usize;
        if idx >= state.var_specs.len().min(MAX_VISIBLE_VARS) {
            return (SemanticOutcome::NotFound, SemanticSideEffect::None);
        }
        return match action {
            SemanticAction::SetValue(text) => {
                state.set_var_value(idx, text);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusTarget::VarInput(idx);
                if let Some(spec) = state.var_specs.get(idx) {
                    let name = spec.name.clone();
                    state.set_status(
                        StatusKind::Info,
                        format!("Editing variable {{{{{}}}}} · Type to live-update preview", name),
                    );
                }
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    match node_id {
        NID_CHK_PIN => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_favorite_selected();
                (SemanticOutcome::Ok, SemanticSideEffect::Persist)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_DUPLICATE => match action {
            SemanticAction::Invoke => {
                state.duplicate_selected();
                (SemanticOutcome::Ok, SemanticSideEffect::Persist)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_DELETE => match action {
            SemanticAction::Invoke => {
                if state.snippets.len() <= 1 {
                    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                } else {
                    state.delete_selected();
                    (SemanticOutcome::Ok, SemanticSideEffect::Persist)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_COPY_EXPANDED => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::CopyExpanded),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_PASTE_CLIP => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::PasteClipboard),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_RESET_VARS => match action {
            SemanticAction::Invoke => {
                if state.var_specs.is_empty() {
                    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                } else {
                    state.reset_variables();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_COPY_RAW => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::CopyRaw),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_EXPORT_TXT => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::ExportTxt),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_TEMPLATE_SOURCE => match action {
            SemanticAction::Invoke => {
                state.start_edit_selected();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_EXPANDED_OUTPUT => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::CopyExpanded),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}

/// Pure host-testable `handle_semantic_act` entry point.
#[allow(dead_code)]
pub fn handle_semantic_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let (outcome, effect) = handle_semantic_act_with_effect(state, node_id, action);
    if outcome == SemanticOutcome::Ok {
        match effect {
            SemanticSideEffect::CopyExpanded => {
                let (expanded, _, _) = state.expand_selected(None);
                if !expanded.is_empty() {
                    state.record_copy(expanded.chars().count(), false);
                }
            }
            SemanticSideEffect::CopyRaw => {
                let raw_len = state
                    .selected_snippet()
                    .map(|s| s.body.chars().count())
                    .unwrap_or(0);
                if raw_len > 0 {
                    state.record_copy(raw_len, true);
                }
            }
            _ => {}
        }
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{HEIGHT, WIDTH};
    use app_semantic::{Role, ST_CHECKED, ST_FOCUSED, ST_SELECTED};

    #[test]
    fn semantic_tree_valid_in_default_and_alternate_states() {
        let mut st = AppState::new(None);

        // 1. Default Expand state
        let t1 = build_semantic_tree(&st, None);
        t1.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert!(t1.len() >= 25);
        assert_eq!(t1.find(NID_TAB_ALL).unwrap().states & ST_SELECTED, ST_SELECTED);
        assert!(t1.find(NID_EXPANDED_OUTPUT).unwrap().value.contains("Rust"));
        assert!(t1.find(NID_STATUS).unwrap().value.contains("AI Code Review Prompt"));

        // 2. Filtered + search state (including empty search result state)
        st.set_search("docker");
        let t2 = build_semantic_tree(&st, None);
        t2.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert!(t2.find(NID_BTN_SEARCH_CLEAR).is_some());
        assert_eq!(t2.find(NID_INPUT_SEARCH).unwrap().states & ST_FOCUSED, ST_FOCUSED);

        st.set_search("zzz_no_match_zzz");
        let t_empty = build_semantic_tree(&st, None);
        t_empty.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert!(t_empty.find(NID_LIST_EMPTY).is_some());
        assert!(t_empty.find(NID_SNIPPET_ROW_BASE).is_none());

        // 3. Editor Mode state
        st.set_search("");
        st.start_edit_selected();
        let t_edit = build_semantic_tree(&st, None);
        t_edit.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert!(t_edit.find(NID_EDIT_TITLE).is_some());
        assert!(t_edit.find(NID_EDIT_BODY).is_some());
        assert!(t_edit.find(NID_BTN_EDIT_SAVE).is_some());
        assert!(t_edit.find(NID_BTN_COPY_EXPANDED).is_none());
    }

    #[test]
    fn handle_semantic_act_supports_invoke_select_toggle_set_value_focus_and_not_found() {
        let mut st = AppState::new(None);

        // Unknown ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Select second snippet row (Docker Compose Logs)
        assert_eq!(
            handle_semantic_act(&mut st, NID_SNIPPET_ROW_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_snippet().unwrap().trigger, ":docker");

        // SetValue on first variable ({{env}}) updates live expanded output
        assert_eq!(
            handle_semantic_act(&mut st, NID_INPUT_VAR_BASE, SemanticAction::SetValue("production")),
            SemanticOutcome::Ok
        );
        let tree_after_var = build_semantic_tree(&st, None);
        tree_after_var.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_eq!(tree_after_var.find(NID_INPUT_VAR_BASE).unwrap().value, "production");
        assert!(tree_after_var
            .find(NID_EXPANDED_OUTPUT)
            .unwrap()
            .value
            .contains("compose.production.yml"));

        // Toggle Pin checkbox
        let was_fav = st.selected_snippet().unwrap().favorite;
        assert_eq!(
            handle_semantic_act(&mut st, NID_CHK_PIN, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_snippet().unwrap().favorite, !was_fav);
        let tree_after_pin = build_semantic_tree(&st, None);
        let pin_node = tree_after_pin.find(NID_CHK_PIN).unwrap();
        assert_eq!(pin_node.role, Role::Checkbox);
        assert_eq!((pin_node.states & ST_CHECKED) != 0, !was_fav);

        // Invoke Copy Result increments use count & updates status
        let uses_before = st.selected_snippet().unwrap().use_count;
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_COPY_EXPANDED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_snippet().unwrap().use_count, uses_before + 1);
        assert!(st.status.contains("Copied expanded snippet"));

        // Focus + SetValue on Search box
        assert_eq!(
            handle_semantic_act(&mut st, NID_INPUT_SEARCH, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(st.focus, FocusTarget::Search);
        assert_eq!(
            handle_semantic_act(&mut st, NID_INPUT_SEARCH, SemanticAction::SetValue("ssh")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_snippet().unwrap().trigger, ":sshtun");

        // Invoke Filter tab & Sort button
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_SEARCH_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_TAB_SHELL, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filter, FilterCategory::Shell);
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_SORT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Editor flow completely via SemanticAction (New -> SetValue fields -> Save)
        let count_before = st.snippets.len();
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_NEW, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_EDIT_TITLE, SemanticAction::SetValue("Semantic Prompt")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_EDIT_TRIGGER, SemanticAction::SetValue(":sem")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_EDIT_CAT_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_EDIT_BODY,
                SemanticAction::SetValue("Run {{cmd=cargo test}} on {{target=host}}")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_EDIT_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.editor.is_none());
        assert_eq!(st.snippets.len(), count_before + 1);
        assert_eq!(st.selected_snippet().unwrap().title, "Semantic Prompt");
        assert_eq!(st.selected_snippet().unwrap().category, Category::Code);
    }

    #[test]
    fn interactive_labels_are_unique_and_extended_actions_work() {
        let mut st = AppState::new(None);
        let check_unique_labels = |tree: &SemanticTree| {
            tree.assert_valid(WIDTH as i32, HEIGHT as i32);
            let mut seen: Vec<&str> = Vec::new();
            for n in tree.nodes() {
                if (n.states & app_semantic::ST_INTERACTIVE) != 0 {
                    assert!(
                        !seen.contains(&n.label.as_str()),
                        "duplicate interactive label '{}' (node {})",
                        n.label,
                        n.id
                    );
                    seen.push(&n.label);
                }
            }
        };

        // Expand mode (default)
        let t_expand = build_semantic_tree(&st, None);
        check_unique_labels(&t_expand);
        // Long expanded output exposes continuation chunk so full text is LLM-readable
        assert!(t_expand.find(NID_EXPANDED_OUTPUT_CONT).is_some());

        // Paging next and prev via semantic act
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_PAGE_PREV, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_PAGE_NEXT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.list_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_PAGE_PREV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.list_scroll, 0);

        // Template Source invoke enters editor mode; check unique labels in editor mode too
        assert_eq!(
            handle_semantic_act(&mut st, NID_TEMPLATE_SOURCE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.editor.is_some());
        check_unique_labels(&build_semantic_tree(&st, None));

        // Paste into editor title/trigger/tags and Shift+Tab reverse focus cycle
        st.focus = FocusTarget::EditTitle;
        assert!(st.paste_into_focused(" Plus"));
        assert!(st.editor.as_ref().unwrap().title.ends_with("Plus"));
        st.focus_prev_var();
        assert_eq!(st.focus, FocusTarget::EditBody);
        st.focus_prev_var();
        assert_eq!(st.focus, FocusTarget::EditTags);

        // Cancel editor via semantic act
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_EDIT_CANCEL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.editor.is_none());

        // Edit var, reset vars, duplicate, delete
        assert_eq!(
            handle_semantic_act(&mut st, NID_INPUT_VAR_BASE, SemanticAction::SetValue("Go")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.var_values[0], "Go");
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_RESET_VARS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.var_values[0], "Rust");
        let n_before = st.snippets.len();
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_DUPLICATE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.snippets.len(), n_before + 1);
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_DELETE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.snippets.len(), n_before);
    }
}
