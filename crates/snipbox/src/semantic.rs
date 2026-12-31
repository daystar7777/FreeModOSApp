//! Pure host-testable OS-Native Semantic UI v3 tree builder, declarative command
//! schema, and `OP_SEMANTIC_ACT` dispatcher for SnipBox.
//!
//! Compiles on BOTH macOS host (`cargo test`) and bare-metal FreeModOS
//! (`x86_64-unknown-none`). Uses the exact window-local `Rect` geometry painted
//! by `render.rs`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, sanitize_utf8, verb_eq, CommandSpec,
    LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST,
    CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
    VALUE_MAX,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    extract_variables, normalize_trigger, parse_tags, AppState, Category, FilterCategory,
    FocusTarget, Snippet, SortMode, StatusKind,
};
use crate::layout::{self, MAX_VISIBLE_VARS, SIDEBAR_ROWS};

// --- Stable, Readable Node ID Ranges (NID_APP_CTL = 1 is reserved) ---
// 10..29  : Tabs / filter & editor category navigation
// 30..59  : Toolbar, sidebar, expand, and editor action buttons / toggles
// 60..79  : Textboxes / variable & editor fields
// 80..119 : Snippet scroll area container and visible list items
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

/// Complete declarative Semantic Control v3 command surface for SnipBox.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "search",
        args: "<QUERY>|clear",
        summary: "Set or clear live snippet search filter",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|ai|shell|email|code|pinned>",
        summary: "Switch category filter tab",
    },
    CommandSpec {
        verb: "sort",
        args: "<usage|pinned|alpha|next|prev>",
        summary: "Set or cycle snippet sort order",
    },
    CommandSpec {
        verb: "select",
        args: "<id|:trigger|row=N|next|prev>",
        summary: "Select snippet by ID, trigger, row, or step",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N|=N>",
        summary: "Scroll snippet sidebar list",
    },
    CommandSpec {
        verb: "var",
        args: "<name|idx>=<VAL>",
        summary: "Set live template variable value",
    },
    CommandSpec {
        verb: "vars.reset",
        args: "",
        summary: "Reset live variables to template defaults",
    },
    CommandSpec {
        verb: "expand",
        args: "",
        summary: "Expand active template with current variables",
    },
    CommandSpec {
        verb: "copy",
        args: "[expanded|raw]",
        summary: "Copy expanded output or raw template to clipboard",
    },
    CommandSpec {
        verb: "paste",
        args: "",
        summary: "Paste clipboard text into focused field",
    },
    CommandSpec {
        verb: "export",
        args: "",
        summary: "Export expanded snippet text to expanded.txt",
    },
    CommandSpec {
        verb: "pin",
        args: "[on|off|toggle]",
        summary: "Pin or unpin selected snippet",
    },
    CommandSpec {
        verb: "new",
        args: "[title=<T> trigger=<TR> cat=<C> tags=<TG> body=<B>]",
        summary: "Open new snippet editor or create snippet directly",
    },
    CommandSpec {
        verb: "edit",
        args: "",
        summary: "Open template editor for selected snippet",
    },
    CommandSpec {
        verb: "editor.set",
        args: "[title=<T>] [trigger=<TR>] [cat=<C>] [tags=<TG>] [body=<B>]",
        summary: "Update fields in active snippet editor",
    },
    CommandSpec {
        verb: "editor.insert_var",
        args: "",
        summary: "Insert {{var=value}} placeholder in editor",
    },
    CommandSpec {
        verb: "editor.save",
        args: "",
        summary: "Save active snippet editor changes",
    },
    CommandSpec {
        verb: "editor.cancel",
        args: "",
        summary: "Cancel active snippet editor",
    },
    CommandSpec {
        verb: "duplicate",
        args: "",
        summary: "Duplicate selected snippet",
    },
    CommandSpec {
        verb: "delete",
        args: "",
        summary: "Delete selected snippet",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Persist snippet library to snippets.dat",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available SnipBox commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full snippet workspace status",
    },
];

/// Platform side-effects requested by a semantic action so bare-metal `main.rs`
/// can perform clipboard/filesystem I/O after `dispatch_semantic_act_logged` releases `&mut client`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticSideEffect {
    None,
    Persist,
    CopyExpanded,
    CopyRaw,
    PasteClipboard,
    ExportTxt,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for SnipBox.
pub fn schema_json(state: &AppState, clipboard_hint: Option<&str>) -> String {
    let tree = build_semantic_tree(state, clipboard_hint);
    app_semantic::format_schema_json("snipbox", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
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

fn format_status_summary(state: &AppState) -> String {
    let mode = if state.editor.is_some() {
        "editor"
    } else {
        "expand"
    };
    let sel = state
        .selected_snippet()
        .map(|s| format!("{} ({})", s.title, s.trigger))
        .unwrap_or_else(|| String::from("none"));
    format!(
        "SnipBox [{}] {}/{} snippets | filter={} sort={} | {}",
        mode,
        state.filtered_ids().len(),
        state.snippets.len(),
        state.filter.label(),
        state.sort.label(),
        sel
    )
}

/// Splits a sanitized string into up to two `VALUE_MAX`-byte UTF-8 chunks so an LLM
/// reading `fmos-bus ui-tree` can read full expanded snippets without Vision screenshots.
fn split_output_chunks(text: &str) -> (String, String) {
    let first = sanitize_utf8(text, VALUE_MAX);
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

/// Builds a deterministic, bounded Semantic Control v3 `SemanticTree` reflecting the
/// exact UI painted for `state`.
pub fn build_semantic_tree(state: &AppState, clipboard_hint: Option<&str>) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, `Role::Command`).
    let ctl_summary = format_status_summary(state);
    tree.app_control(layout::app_control_rect(), "SnipBox Control", &ctl_summary);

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

    // 2. Left Sidebar: Sort toggle, ScrollArea container, Visible Snippet Rows, Pager buttons.
    let sort_label = format!("Sort: {}", state.sort.label());
    tree.push(
        NID_BTN_SORT,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST,
        layout::sort_toggle_rect(),
        &sort_label,
        state.sort.label(),
    );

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
    tree.push(
        NID_LIST_SNIPPETS,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        layout::sidebar_panel_rect(),
        "Snippets List",
        &list_summary,
    );

    if visible_rows == 0 {
        let panel = layout::sidebar_panel_rect();
        tree.push_child(
            NID_LIST_EMPTY,
            NID_LIST_SNIPPETS,
            Role::Label,
            ST_VISIBLE,
            Rect::from_xywh(panel.left + 14, panel.top + 56, panel.width() - 28, 44),
            "No matching snippets",
            "",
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
            tree.list_item_in(
                NID_SNIPPET_ROW_BASE + (slot as u32),
                NID_LIST_SNIPPETS,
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
        tree.document(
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
            let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_ADJUST;
            if state.focus == FocusTarget::VarInput(i) {
                st |= ST_FOCUSED;
            }
            tree.push(
                NID_INPUT_VAR_BASE + (i as u32),
                Role::Textbox,
                st,
                layout::var_field_rect(i),
                &label,
                val,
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
        tree.push(
            NID_TEMPLATE_SOURCE,
            Role::Document,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_SCROLL | CAP_INVOKE,
            layout::template_body_rect(),
            "Template Source",
            &snip.body,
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
        tree.push(
            NID_EXPANDED_OUTPUT,
            Role::Document,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_INVOKE,
            pb,
            "Live Expanded Output",
            &out_first,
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

fn handle_list_scroll_arg(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = state.filtered_ids().len();
    let max_scroll = total.saturating_sub(SIDEBAR_ROWS);
    let next = if verb_eq(s, "up") {
        state.list_scroll.saturating_sub(1)
    } else if verb_eq(s, "down") {
        (state.list_scroll + 1).min(max_scroll)
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.list_scroll.saturating_sub(SIDEBAR_ROWS)
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        (state.list_scroll + SIDEBAR_ROWS).min(max_scroll)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        0
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        max_scroll
    } else if let Some(v) =
        parse_adjust_delta(s, state.list_scroll as i32, 1, 0, max_scroll as i32)
    {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    state.list_scroll = next;
    let start = if total == 0 { 0 } else { state.list_scroll + 1 };
    let end = (state.list_scroll + SIDEBAR_ROWS).min(total);
    state.set_status(
        StatusKind::Info,
        format!("Showing snippets {}-{} of {}", start, end, total),
    );
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against SnipBox state.
pub fn execute_command(state: &mut AppState, raw: &str) -> (SemanticOutcome, SemanticSideEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    if verb_eq(verb, "search") {
        let q = unquote_if_wrapped(args);
        if q.is_empty() || verb_eq(q, "clear") {
            state.set_search("");
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "search", "clear", "");
        } else {
            state.set_search(q);
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "search", q, &state.status.clone());
        }
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "filter") {
        let Some(cat) = FilterCategory::from_name(args) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.set_filter(cat);
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "filter", cat.label(), &state.status.clone());
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "sort") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            state.cycle_sort();
        } else if verb_eq(a, "prev") {
            state.set_sort(state.sort.prev());
        } else if let Some(mode) = SortMode::from_name(a) {
            state.set_sort(mode);
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        let lbl = state.sort.label();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "sort", lbl, "ok");
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "select") {
        let a = unquote_if_wrapped(args);
        if a.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        if verb_eq(a, "next") {
            state.step_selection(1, SIDEBAR_ROWS);
        } else if verb_eq(a, "prev") {
            state.step_selection(-1, SIDEBAR_ROWS);
        } else if let Some(row_s) = parse_kv_arg(args, "row") {
            let Ok(row) = row_s.parse::<usize>() else {
                return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
            };
            let ids = state.filtered_ids();
            let Some(&id) = ids.get(state.list_scroll + row) else {
                return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
            };
            state.select_snippet(id, true);
        } else if let Ok(id) = a.parse::<u32>() {
            if !state.snippets.iter().any(|s| s.id == id) {
                return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
            }
            state.select_snippet(id, true);
        } else {
            let needle = a.to_ascii_lowercase();
            let needle_bare = needle.trim_start_matches(':');
            let found = state
                .snippets
                .iter()
                .find(|s| {
                    let tl = s.trigger.to_ascii_lowercase();
                    tl == needle || tl.trim_start_matches(':') == needle_bare
                })
                .or_else(|| {
                    state
                        .snippets
                        .iter()
                        .find(|s| s.title.to_ascii_lowercase().contains(&needle))
                })
                .map(|s| s.id);
            let Some(id) = found else {
                return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
            };
            state.select_snippet(id, true);
        }
        let target = state
            .selected_snippet()
            .map(|s| s.trigger.clone())
            .unwrap_or_default();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "select", &target, "ok");
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "scroll") {
        let out = handle_list_scroll_arg(state, args);
        if out == SemanticOutcome::Ok {
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "scroll", "Snippets List", args.trim());
        }
        return (out, SemanticSideEffect::None);
    }

    if verb_eq(verb, "var") {
        if state.var_specs.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        let trimmed = args.trim();
        let (key, val) = if let Some(eq) = trimmed.find('=') {
            (trimmed[..eq].trim(), unquote_if_wrapped(&trimmed[eq + 1..]))
        } else {
            let (k, rest) = parse_command_line(trimmed);
            if k.is_empty() {
                return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
            }
            (k, unquote_if_wrapped(rest))
        };
        let idx = if let Ok(n) = key.parse::<usize>() {
            (n < state.var_specs.len()).then_some(n)
        } else {
            state
                .var_specs
                .iter()
                .position(|v| v.name.eq_ignore_ascii_case(key))
        };
        let Some(i) = idx else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.set_var_value(i, val);
        let vname = state.var_specs[i].name.clone();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "var", &vname, val);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "vars.reset") {
        if state.var_specs.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.reset_variables();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "vars.reset", "Live Variables", "defaults");
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "expand") {
        let Some(_) = state.selected_snippet() else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        let (expanded, _, stats) = state.expand_selected(None);
        let preview = sanitize_utf8(&expanded, 72);
        state.set_status(
            StatusKind::Success,
            format!("Expanded ({}c/{}w): {}", stats.chars, stats.words, preview),
        );
        state.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "expand",
            "Live Expanded Output",
            &format!("{} chars", stats.chars),
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "copy") {
        let a = args.trim();
        let eff = if a.is_empty() || verb_eq(a, "expanded") {
            SemanticSideEffect::CopyExpanded
        } else if verb_eq(a, "raw") || verb_eq(a, "template") {
            SemanticSideEffect::CopyRaw
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "copy",
            if eff == SemanticSideEffect::CopyRaw { "raw" } else { "expanded" },
            "clipboard",
        );
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "paste") {
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "paste", "clipboard", "focused");
        return (SemanticOutcome::Ok, SemanticSideEffect::PasteClipboard);
    }

    if verb_eq(verb, "export") {
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "export", "expanded.txt", "requested");
        return (SemanticOutcome::Ok, SemanticSideEffect::ExportTxt);
    }

    if verb_eq(verb, "pin") {
        let Some(cur_fav) = state.selected_snippet().map(|s| s.favorite) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        let a = args.trim();
        let want = if a.is_empty() || verb_eq(a, "toggle") {
            !cur_fav
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            true
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            false
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        if want != cur_fav {
            state.toggle_favorite_selected();
        } else {
            state.set_status(
                StatusKind::Info,
                String::from(if want { "Snippet already pinned" } else { "Snippet already unpinned" }),
            );
        }
        state.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "pin",
            "Pin Snippet",
            if want { "on" } else { "off" },
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::Persist);
    }

    if verb_eq(verb, "new") {
        if args.is_empty() {
            state.start_new_editor();
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "new", "editor", "opened");
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        let Some(title) = parse_kv_arg(args, "title").filter(|s| !s.trim().is_empty()) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        let Some(body) = parse_kv_arg(args, "body").filter(|s| !s.trim().is_empty()) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        let trigger = normalize_trigger(parse_kv_arg(args, "trigger").unwrap_or(":custom"));
        let category = parse_kv_arg(args, "cat")
            .or_else(|| parse_kv_arg(args, "category"))
            .and_then(Category::from_name)
            .unwrap_or(Category::Ai);
        let tags = parse_tags(parse_kv_arg(args, "tags").unwrap_or("custom"));
        let id = state.next_id;
        state.next_id += 1;
        state.snippets.push(Snippet {
            id,
            title: String::from(title.trim()),
            trigger: trigger.clone(),
            category,
            tags,
            body: String::from(body),
            favorite: false,
            use_count: 0,
        });
        state.editor = None;
        state.dirty = true;
        state.filter = FilterCategory::All;
        state.search.clear();
        state.select_snippet(id, true);
        state.set_status(
            StatusKind::Success,
            format!("Created snippet '{}' ({})", title.trim(), trigger),
        );
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "new", &trigger, title.trim());
        return (SemanticOutcome::Ok, SemanticSideEffect::Persist);
    }

    if verb_eq(verb, "edit") {
        state.start_edit_selected();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "edit", "editor", "opened");
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "editor.set") {
        if state.editor.is_none() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        let mut changed = false;
        if let Some(title) = parse_kv_arg(args, "title") {
            let clean: String = title.chars().filter(|c| !c.is_control()).take(48).collect();
            if let Some(ed) = state.editor.as_mut() {
                ed.title = clean;
            }
            changed = true;
        }
        if let Some(trig) = parse_kv_arg(args, "trigger") {
            let clean: String = trig
                .chars()
                .filter(|c| !c.is_control() && *c != ' ')
                .take(20)
                .collect();
            if let Some(ed) = state.editor.as_mut() {
                ed.trigger = clean;
            }
            changed = true;
        }
        if let Some(cat_s) = parse_kv_arg(args, "cat").or_else(|| parse_kv_arg(args, "category")) {
            let Some(cat) = Category::from_name(cat_s) else {
                return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
            };
            if let Some(ed) = state.editor.as_mut() {
                ed.category = cat;
            }
            changed = true;
        }
        if let Some(tags) = parse_kv_arg(args, "tags") {
            let clean: String = tags.chars().filter(|c| !c.is_control()).take(64).collect();
            if let Some(ed) = state.editor.as_mut() {
                ed.tags_text = clean;
            }
            changed = true;
        }
        if let Some(body) = parse_kv_arg(args, "body") {
            let clean: String = body
                .chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .take(1200)
                .collect();
            if let Some(ed) = state.editor.as_mut() {
                ed.body = clean;
            }
            changed = true;
        }
        if !changed {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.set_status(StatusKind::Info, String::from("Updated snippet editor fields"));
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "editor.set", "editor", "updated");
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "editor.insert_var") {
        if state.editor.is_none() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.insert_var_placeholder_in_editor();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "editor.insert_var", "Template Body", "inserted");
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "editor.save") {
        if state.editor.is_none() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        return if state.save_editor() {
            state
                .sem_log
                .log_cmd(0, LogActor::Agent, 0, "editor.save", "snippets.dat", "saved");
            (SemanticOutcome::Ok, SemanticSideEffect::Persist)
        } else {
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        };
    }

    if verb_eq(verb, "editor.cancel") {
        if state.editor.is_none() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.cancel_editor();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "editor.cancel", "editor", "cancelled");
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "duplicate") || verb_eq(verb, "dup") {
        if state.selected_snippet().is_none() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.duplicate_selected();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "duplicate", "snippet", "duplicated");
        return (SemanticOutcome::Ok, SemanticSideEffect::Persist);
    }

    if verb_eq(verb, "delete") || verb_eq(verb, "del") {
        if state.snippets.len() <= 1 || state.selected_snippet().is_none() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.delete_selected();
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "delete", "snippet", "deleted");
        return (SemanticOutcome::Ok, SemanticSideEffect::Persist);
    }

    if verb_eq(verb, "save") {
        state.dirty = true;
        state.set_status(
            StatusKind::Success,
            String::from("Queued save to /home/.appdata/snipbox/snippets.dat"),
        );
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "save", "snippets.dat", "requested");
        return (SemanticOutcome::Ok, SemanticSideEffect::Persist);
    }

    if verb_eq(verb, "help") {
        let mut verbs = String::from("Commands: ");
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                verbs.push_str(", ");
            }
            verbs.push_str(c.verb);
        }
        state.set_status(StatusKind::Info, verbs);
        state.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "help",
            "snipbox",
            &format!("{} commands", COMMANDS.len()),
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state, None);
        let msg = format!(
            "Schema v3: snipbox v{} ({} cmds, {} bytes)",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            js.len()
        );
        state.set_status(StatusKind::Info, msg.clone());
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "schema", "snipbox", &msg);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "status") {
        let summary = format_status_summary(state);
        state.set_status(StatusKind::Info, summary.clone());
        state
            .sem_log
            .log_cmd(0, LogActor::Agent, 0, "status", "snipbox", &summary);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
}

/// Pure semantic action handler returning both the `SemanticOutcome` and any platform
/// side-effect (clipboard / persistence / export) to perform in `main.rs`.
pub fn handle_semantic_act_with_effect(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`), supporting Command + SetValue fallback.
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                let summary = format_status_summary(state);
                state.set_status(StatusKind::Info, summary);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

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
                SemanticAction::Adjust(arg) => {
                    let s = arg.trim();
                    if verb_eq(s, "inc") || s.starts_with('+') {
                        state.cycle_sort();
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    } else if verb_eq(s, "dec") || s.starts_with('-') {
                        state.set_sort(state.sort.prev());
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    } else if let Some(m) = SortMode::from_name(s) {
                        state.set_sort(m);
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NID_LIST_SNIPPETS => {
            return match action {
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    (handle_list_scroll_arg(state, arg), SemanticSideEffect::None)
                }
                SemanticAction::Focus => {
                    state.focus = FocusTarget::None;
                    state.set_status(StatusKind::Info, String::from("Focused snippets list"));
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
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Scroll(_) => {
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
            SemanticAction::Adjust(arg) => {
                let cur = state
                    .var_values
                    .get(idx)
                    .and_then(|v| v.trim().parse::<i32>().ok())
                    .unwrap_or(0);
                let Some(next) = parse_adjust_delta(arg, cur, 1, -1_000_000, 1_000_000) else {
                    return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
                };
                state.set_var_value(idx, &format!("{}", next));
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
            SemanticAction::SetValue(body) => {
                let clean: String = body
                    .chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .take(1200)
                    .collect();
                if clean.trim().is_empty() {
                    return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
                }
                if let Some(snip) = state.selected_snippet_mut() {
                    snip.body = clean;
                }
                state.dirty = true;
                state.sync_variables_from_selected();
                state.set_status(StatusKind::Success, String::from("Updated template source"));
                (SemanticOutcome::Ok, SemanticSideEffect::Persist)
            }
            SemanticAction::Focus | SemanticAction::Scroll(_) => {
                state.set_status(StatusKind::Info, String::from("Viewing template source"));
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_EXPANDED_OUTPUT => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::CopyExpanded),
            SemanticAction::Focus | SemanticAction::Scroll(_) => {
                let (_, _, stats) = state.expand_selected(None);
                state.set_status(
                    StatusKind::Info,
                    format!(
                        "Expanded output: {} chars, {} words, {} lines",
                        stats.chars, stats.words, stats.lines
                    ),
                );
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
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
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, CAP_COMMAND,
        CAP_SET_VALUE, SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_SELECTED,
    };

    fn validate_json(s: &str) -> Result<(), String> {
        struct P<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> P<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn val(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.obj(),
                    Some(b'[') => self.arr(),
                    Some(b'"') => self.str_(),
                    Some(b'0'..=b'9' | b'-') => self.num(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    o => Err(format!("bad token {:?} at {}", o, self.i)),
                }
            }
            fn obj(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.str_()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.val()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        o => return Err(format!("bad obj sep {:?} at {}", o, self.i)),
                    }
                }
            }
            fn arr(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.val()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        o => return Err(format!("bad arr sep {:?} at {}", o, self.i)),
                    }
                }
            }
            fn str_(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 2;
                        }
                        c if c < 0x20 => return Err(format!("control byte {} at {}", c, self.i)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn num(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad num at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = P {
            b: s.as_bytes(),
            i: 0,
        };
        p.val()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_valid_v3_in_default_and_alternate_states() {
        let mut st = AppState::new(None);

        // 1. Default Expand state
        let t1 = build_semantic_tree(&st, None);
        t1.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        let ctl = t1.find(NID_APP_CTL).expect("NID_APP_CTL must exist");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "SnipBox Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);
        assert_eq!(t1.find(NID_LIST_SNIPPETS).unwrap().role, Role::ScrollArea);
        assert_eq!(
            t1.find(NID_SNIPPET_ROW_BASE).unwrap().parent_id,
            NID_LIST_SNIPPETS
        );
        assert!(t1.len() >= 25);
        assert_eq!(t1.find(NID_TAB_ALL).unwrap().states & ST_SELECTED, ST_SELECTED);
        assert!(t1.find(NID_EXPANDED_OUTPUT).unwrap().value.contains("Rust"));
        assert!(t1.find(NID_STATUS).unwrap().value.contains("AI Code Review Prompt"));

        // 2. Filtered + search state (including empty search result state)
        st.set_search("docker");
        let t2 = build_semantic_tree(&st, None);
        t2.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert!(t2.find(NID_BTN_SEARCH_CLEAR).is_some());
        assert_eq!(t2.find(NID_INPUT_SEARCH).unwrap().states & ST_FOCUSED, ST_FOCUSED);

        st.set_search("zzz_no_match_zzz");
        let t_empty = build_semantic_tree(&st, None);
        t_empty.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert!(t_empty.find(NID_LIST_EMPTY).is_some());
        assert_eq!(
            t_empty.find(NID_LIST_EMPTY).unwrap().parent_id,
            NID_LIST_SNIPPETS
        );
        assert!(t_empty.find(NID_SNIPPET_ROW_BASE).is_none());

        // 3. Editor Mode state
        st.set_search("");
        st.start_edit_selected();
        let t_edit = build_semantic_tree(&st, None);
        t_edit.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert!(t_edit.find(NID_EDIT_TITLE).is_some());
        assert!(t_edit.find(NID_EDIT_BODY).is_some());
        assert!(t_edit.find(NID_BTN_EDIT_SAVE).is_some());
        assert!(t_edit.find(NID_BTN_COPY_EXPANDED).is_none());
    }

    #[test]
    fn handle_semantic_act_supports_all_eight_actions_and_not_found() {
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
        // Adjust numeric variable ({{lines=120}} at index 2)
        assert_eq!(
            handle_semantic_act(&mut st, NID_INPUT_VAR_BASE + 2, SemanticAction::Adjust("+30")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.var_values[2], "150");

        let tree_after_var = build_semantic_tree(&st, None);
        tree_after_var.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_eq!(tree_after_var.find(NID_INPUT_VAR_BASE).unwrap().value, "production");
        assert!(tree_after_var
            .find(NID_EXPANDED_OUTPUT)
            .unwrap()
            .value
            .contains("compose.production.yml"));

        // Scroll & Adjust on NID_LIST_SNIPPETS
        assert_eq!(
            handle_semantic_act(&mut st, NID_LIST_SNIPPETS, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.list_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut st, NID_LIST_SNIPPETS, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert!(st.list_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut st, NID_LIST_SNIPPETS, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.list_scroll, 0);

        // Adjust on NID_BTN_SORT
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_SORT, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.sort, SortMode::Pinned);
        assert_eq!(
            handle_semantic_act(&mut st, NID_BTN_SORT, SemanticAction::Adjust("dec")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.sort, SortMode::Usage);

        // Scroll on NID_EXPANDED_OUTPUT and NID_TEMPLATE_SOURCE
        assert_eq!(
            handle_semantic_act(&mut st, NID_EXPANDED_OUTPUT, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_TEMPLATE_SOURCE, SemanticAction::Focus),
            SemanticOutcome::Ok
        );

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
    fn app_ctl_commands_and_set_value_fallback_cover_all_features() {
        let mut st = AppState::new(None);

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::SetValue("select :docker")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_snippet().unwrap().trigger, ":docker");

        // var, expand, copy, export, vars.reset
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("var env=\"prod-eu\"")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.var_values[0], "prod-eu");
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("expand")),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("compose.prod-eu.yml"));

        let (o_copy, e_copy) = handle_semantic_act_with_effect(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("copy raw"),
        );
        assert_eq!((o_copy, e_copy), (SemanticOutcome::Ok, SemanticSideEffect::CopyRaw));

        let (o_exp, e_exp) = handle_semantic_act_with_effect(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("export"),
        );
        assert_eq!((o_exp, e_exp), (SemanticOutcome::Ok, SemanticSideEffect::ExportTxt));

        let (o_paste, e_paste) = handle_semantic_act_with_effect(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("paste"),
        );
        assert_eq!(
            (o_paste, e_paste),
            (SemanticOutcome::Ok, SemanticSideEffect::PasteClipboard)
        );

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("vars.reset")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.var_values[0], "staging");

        // search, filter, sort, scroll, pin
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("search ssh")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.search, "ssh");
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("search clear")),
            SemanticOutcome::Ok
        );
        assert!(st.search.is_empty());
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("filter shell")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filter, FilterCategory::Shell);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("filter all")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("sort alpha")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.sort, SortMode::Alpha);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("scroll down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.list_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("pin off")),
            SemanticOutcome::Ok
        );
        assert!(!st.selected_snippet().unwrap().favorite);

        // Inline new + edit + editor.set + editor.insert_var + editor.save + duplicate + delete + save
        let before = st.snippets.len();
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command(
                    "new title=\"Deploy Note\" trigger=:dep cat=shell tags=ops,k8s body=\"kubectl apply -f {{file=app.yaml}}\""
                )
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.snippets.len(), before + 1);
        assert_eq!(st.selected_snippet().unwrap().trigger, ":dep");

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("edit")),
            SemanticOutcome::Ok
        );
        assert!(st.editor.is_some());
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("editor.set title=\"Deploy Note v2\" cat=code")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("editor.insert_var")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("editor.save")),
            SemanticOutcome::Ok
        );
        assert!(st.editor.is_none());
        assert_eq!(st.selected_snippet().unwrap().title, "Deploy Note v2");
        assert_eq!(st.selected_snippet().unwrap().category, Category::Code);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("duplicate")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.snippets.len(), before + 2);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("delete")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.snippets.len(), before + 1);

        let (o_save, e_save) = handle_semantic_act_with_effect(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("save"),
        );
        assert_eq!((o_save, e_save), (SemanticOutcome::Ok, SemanticSideEffect::Persist));

        // help, schema, status
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("Commands:"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );
        assert!(st.status.contains("SnipBox"));

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "bogus_cmd",
            "filter invalid",
            "sort bogus",
            "select :nonexistent",
            "scroll sideways",
            "var nope=1",
            "copy invalid",
            "pin maybe",
            "editor.save",
            "editor.cancel",
        ] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&st, None).assert_valid_v3(WIDTH as i32, HEIGHT as i32);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut st = AppState::new(None);
        // Startup lifecycle entry already recorded
        assert!(st.sem_log.entries().iter().any(|e| e.verb == "app.start"));

        let tree = build_semantic_tree(&st, None);
        let mut outer_log = core::mem::replace(&mut st.sem_log, SemanticLogger::new("snipbox"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("filter shell")),
            &mut outer_log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        merge_semantic_log(&mut outer_log, &st.sem_log);
        st.sem_log = outer_log;

        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.filter, FilterCategory::Shell);
        assert!(st.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));
        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let st = AppState::new(None);
        let json = schema_json(&st, None);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must produce strictly valid JSON");
        assert!(json.contains("\"app_id\":\"snipbox\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&AppState::new(None), None)"
        );
    }

    #[test]
    fn interactive_labels_are_unique_and_extended_actions_work() {
        let mut st = AppState::new(None);
        let check_unique_labels = |tree: &SemanticTree| {
            tree.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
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
