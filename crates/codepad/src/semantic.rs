//! OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command catalog,
//! declarative JSON schema generator, and `OP_SEMANTIC_ACT` dispatcher for CodePad Editor.
//!
//! Compiles on BOTH host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{
    contains_secret_pattern, format_schema_json, parse_adjust_delta, parse_command_line,
    parse_kv_arg, sanitize_utf8, verb_eq, CommandSpec, Role, SemanticAction, SemanticOutcome,
    SemanticTree, CAP_ADJUST, CAP_INVOKE, CAP_SELECT, CAP_TOGGLE, ST_ENABLED, ST_INTERACTIVE,
    ST_SECRET, ST_SELECTED, ST_VISIBLE, VALUE_MAX,
};

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    sanitize_home_filename, CodePadState, FocusTarget, Layout, ToolbarId, MAX_DRAWER_ROWS,
    MAX_VISIBLE_TABS,
};
use crate::highlight::Language;

// ---------------------------------------------------------------------------
// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved by app_semantic)
// ---------------------------------------------------------------------------

// Visible document tabs (10..=14) and per-tab close buttons (20..=24)
pub const ID_TAB_BASE: u32 = 10;
pub const ID_TAB_CLOSE_BASE: u32 = 20;
pub const ID_TAB_NEW: u32 = 29;

// Toolbar controls (30..=39)
pub const ID_BTN_NEW: u32 = 30;
pub const ID_BTN_OPEN: u32 = 31;
pub const ID_BTN_SAVE: u32 = 32;
pub const ID_BTN_UNDO: u32 = 33;
pub const ID_BTN_REDO: u32 = 34;
pub const ID_BTN_FIND: u32 = 35;
pub const ID_CHK_WRAP: u32 = 36;
pub const ID_BTN_LANG: u32 = 37;
pub const ID_BTN_COPY: u32 = 38;
pub const ID_BTN_PASTE: u32 = 39;

// Collapsible Find & Replace bar (40..=46)
pub const ID_INPUT_FIND: u32 = 40;
pub const ID_LBL_MATCHES: u32 = 41;
pub const ID_INPUT_REPLACE: u32 = 42;
pub const ID_BTN_FIND_NEXT: u32 = 43;
pub const ID_BTN_REPLACE: u32 = 44;
pub const ID_BTN_REPLACE_ALL: u32 = 45;
pub const ID_BTN_FIND_CLOSE: u32 = 46;

// Collapsible /home file browser drawer (50..=67)
pub const ID_DRAWER_HEADING: u32 = 50;
pub const ID_DRAWER_REFRESH: u32 = 51;
pub const ID_DRAWER_CLOSE: u32 = 52;
pub const ID_DRAWER_SCROLL: u32 = 53;
pub const ID_DRAWER_FILE_BASE: u32 = 54;

// Active code editor document & status bar (70, 80..=81)
pub const ID_EDITOR_DOC: u32 = 70;
pub const ID_STATUS_LEFT: u32 = 80;
pub const ID_STATUS_RIGHT: u32 = 81;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab.new",
        args: "",
        summary: "Create a new untitled editor tab",
    },
    CommandSpec {
        verb: "tab.select",
        args: "<idx|title|next|prev>",
        summary: "Switch active document tab",
    },
    CommandSpec {
        verb: "tab.close",
        args: "[idx]",
        summary: "Close active or specified document tab",
    },
    CommandSpec {
        verb: "file.open",
        args: "<path>",
        summary: "Open a file from disk into a tab",
    },
    CommandSpec {
        verb: "file.save",
        args: "[path]",
        summary: "Save active tab to /home (optional path)",
    },
    CommandSpec {
        verb: "file.drawer",
        args: "<on|off|toggle|refresh>",
        summary: "Control /home file browser drawer",
    },
    CommandSpec {
        verb: "doc.set",
        args: "<TEXT>",
        summary: "Replace active document buffer text",
    },
    CommandSpec {
        verb: "doc.insert",
        args: "<TEXT>",
        summary: "Insert text at active cursor position",
    },
    CommandSpec {
        verb: "doc.append",
        args: "<TEXT>",
        summary: "Append text to end of active document",
    },
    CommandSpec {
        verb: "doc.clear",
        args: "",
        summary: "Clear active document buffer (undoable)",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last edit in active tab",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo last undone edit in active tab",
    },
    CommandSpec {
        verb: "copy",
        args: "",
        summary: "Copy selection or current line to clipboard",
    },
    CommandSpec {
        verb: "cut",
        args: "",
        summary: "Cut selection or current line to clipboard",
    },
    CommandSpec {
        verb: "paste",
        args: "",
        summary: "Paste clipboard text at cursor",
    },
    CommandSpec {
        verb: "select.all",
        args: "",
        summary: "Select entire active buffer",
    },
    CommandSpec {
        verb: "goto",
        args: "<line[:col]>",
        summary: "Jump cursor to 1-based line and column",
    },
    CommandSpec {
        verb: "cursor",
        args: "<start|end|home|line_end|up|down|left|right|page_up|page_down>",
        summary: "Move editor cursor programmatically",
    },
    CommandSpec {
        verb: "find.bar",
        args: "<on|off|toggle>",
        summary: "Show, hide, or toggle Find & Replace bar",
    },
    CommandSpec {
        verb: "find",
        args: "<QUERY>",
        summary: "Open Find bar and search active buffer",
    },
    CommandSpec {
        verb: "find.next",
        args: "",
        summary: "Jump to next search match",
    },
    CommandSpec {
        verb: "replace.set",
        args: "<TEXT>",
        summary: "Set replacement text in Find & Replace bar",
    },
    CommandSpec {
        verb: "replace",
        args: "[query=<Q> with=<R>]",
        summary: "Replace current search match",
    },
    CommandSpec {
        verb: "replace.all",
        args: "[query=<Q> with=<R>]",
        summary: "Replace all search matches (single undo step)",
    },
    CommandSpec {
        verb: "wrap",
        args: "<on|off|toggle>",
        summary: "Toggle editor word wrap",
    },
    CommandSpec {
        verb: "lang",
        args: "<rust|c|python|json|markdown|toml|plain|next>",
        summary: "Set or cycle syntax highlighting language",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N>",
        summary: "Scroll active editor viewport",
    },
    CommandSpec {
        verb: "drawer.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll /home file browser drawer",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available CodePad commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 JSON schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh live tab, cursor, and log status",
    },
];

/// Host/OS environment inputs optionally supplied before handling a semantic action.
#[derive(Debug, Default, Clone, Copy)]
pub struct SemanticEnv<'a> {
    pub clipboard_text: Option<&'a str>,
}

/// Side effects requested by `handle_semantic_act` for the OS event loop to execute.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub save_active: bool,
    pub refresh_home: bool,
    pub open_path: Option<String>,
    pub copy_text: Option<String>,
}

fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return false;
    }
    for i in 0..=(hb.len() - nb.len()) {
        if hb[i..i + nb.len()].eq_ignore_ascii_case(nb) {
            return true;
        }
    }
    false
}

pub fn line_looks_sensitive(line: &str) -> bool {
    if contains_secret_pattern(line) {
        return true;
    }
    const MARKERS: [&str; 8] = [
        "password",
        "passwd",
        "secret",
        "api_key",
        "apikey",
        "token",
        "private_key",
        "authorization",
    ];
    for m in MARKERS {
        if contains_ascii_ci(line, m) {
            return true;
        }
    }
    // Redact JWT-like bearer payloads (`eyJ... . eyJ...`)
    if line.contains("eyJ") && line.bytes().filter(|&b| b == b'.').count() >= 2 {
        return true;
    }
    false
}

/// Produce a bounded, sanitized, secret-safe preview of the active document
/// suitable for `Role::Document` in the OS Semantic UI Tree.
pub fn safe_document_preview(text: &str) -> String {
    let mut out = String::new();
    for line in text.split('\n').take(6) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(" | ");
        }
        if line_looks_sensitive(trimmed) {
            if let Some(pos) = trimmed.find('=').or_else(|| trimmed.find(':')) {
                let key = trimmed[..pos].trim();
                if !key.is_empty() && key.len() <= 24 {
                    out.push_str(key);
                    out.push_str("=[REDACTED]");
                } else {
                    out.push_str("[REDACTED]");
                }
            } else {
                out.push_str("[REDACTED]");
            }
        } else {
            out.push_str(trimmed);
        }
        if out.len() >= VALUE_MAX + 16 {
            break;
        }
    }
    sanitize_utf8(&out, VALUE_MAX)
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for CodePad Editor.
pub fn schema_json(state: &CodePadState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("codepad", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the full window-local OS-native Semantic Control v3 tree for CodePad.
pub fn build_semantic_tree(state: &CodePadState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let doc = state.doc();
    let (ln, col) = doc.cursor_line_col();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} ({}) | Ln {ln}, Col {col} | {} tabs | {}",
        doc.title,
        doc.language.label(),
        state.tabs.len(),
        if state.word_wrap { "Wrap" } else { "NoWrap" }
    );
    tree.app_control(Layout::app_control_rect(), "CodePad Control", &ctl_summary);

    // 1. Top tab bar: visible tabs, close buttons, and "+ New" button
    let (start, end) = state.visible_tab_range();
    for (slot, tab_idx) in (start..end).enumerate() {
        let tab = &state.tabs[tab_idx];
        let tab_label = if tab.dirty {
            format!("*{}", tab.title)
        } else {
            tab.title.clone()
        };
        tree.tab(
            ID_TAB_BASE + slot as u32,
            Layout::tab_select_rect(slot, state.tabs.len(), state.tab_scroll),
            &tab_label,
            tab_idx == state.active_tab,
            false,
        );
        let close_lbl = format!("Close {}", tab.title);
        tree.button(
            ID_TAB_CLOSE_BASE + slot as u32,
            Layout::tab_close_rect(slot, state.tabs.len(), state.tab_scroll),
            &close_lbl,
            true,
            false,
        );
    }
    tree.button(
        ID_TAB_NEW,
        Layout::tab_new_rect(state.tabs.len(), state.tab_scroll),
        "+ New Tab",
        state.tabs.len() < crate::engine::MAX_TABS,
        false,
    );

    // 2. Toolbar buttons & Word Wrap checkbox
    tree.button(
        ID_BTN_NEW,
        Layout::toolbar_rect_for(ToolbarId::New),
        "New",
        true,
        false,
    );
    tree.push(
        ID_BTN_OPEN,
        Role::Button,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_INVOKE
            | CAP_TOGGLE
            | if state.open_drawer_open { ST_SELECTED } else { 0 },
        Layout::toolbar_rect_for(ToolbarId::OpenHome),
        "Open /home",
        "",
    );
    tree.button(
        ID_BTN_SAVE,
        Layout::toolbar_rect_for(ToolbarId::Save),
        "Save",
        true,
        doc.dirty,
    );
    tree.button(
        ID_BTN_UNDO,
        Layout::toolbar_rect_for(ToolbarId::Undo),
        "Undo",
        doc.can_undo(),
        false,
    );
    tree.button(
        ID_BTN_REDO,
        Layout::toolbar_rect_for(ToolbarId::Redo),
        "Redo",
        doc.can_redo(),
        false,
    );
    tree.push(
        ID_BTN_FIND,
        Role::Button,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_INVOKE
            | CAP_TOGGLE
            | if state.find_bar_open { ST_SELECTED } else { 0 },
        Layout::toolbar_rect_for(ToolbarId::Find),
        "Find",
        "",
    );
    tree.checkbox(
        ID_CHK_WRAP,
        Layout::toolbar_rect_for(ToolbarId::WordWrap),
        "Word Wrap",
        state.word_wrap,
        true,
    );
    let lang_lbl = format!("Language: {}", doc.language.label());
    tree.push(
        ID_BTN_LANG,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT | CAP_ADJUST,
        Layout::toolbar_rect_for(ToolbarId::Language),
        &lang_lbl,
        "",
    );
    tree.button(
        ID_BTN_COPY,
        Layout::toolbar_rect_for(ToolbarId::Copy),
        "Copy",
        true,
        false,
    );
    tree.button(
        ID_BTN_PASTE,
        Layout::toolbar_rect_for(ToolbarId::Paste),
        "Paste",
        true,
        false,
    );

    // 3. Collapsible Find & Replace bar
    if state.find_bar_open {
        tree.textbox(
            ID_INPUT_FIND,
            Layout::find_input_rect(),
            "Find",
            &state.find_query,
            state.focus == FocusTarget::FindInput,
        );
        tree.label_val(
            ID_LBL_MATCHES,
            Layout::find_matches_rect(),
            "Matches",
            &state.match_counter_text(),
        );
        tree.textbox(
            ID_INPUT_REPLACE,
            Layout::replace_input_rect(),
            "Replace",
            &state.replace_query,
            state.focus == FocusTarget::ReplaceInput,
        );
        tree.button(
            ID_BTN_FIND_NEXT,
            Layout::find_next_rect(),
            "Find Next",
            !state.find_query.is_empty(),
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

    // 4. Collapsible /home file browser drawer (ScrollArea parent + child ListItems)
    if state.open_drawer_open {
        tree.heading(
            ID_DRAWER_HEADING,
            Layout::drawer_heading_rect(state.find_bar_open),
            "/home Files",
        );
        tree.button(
            ID_DRAWER_REFRESH,
            Layout::drawer_refresh_rect(state.find_bar_open),
            "Refresh /home",
            true,
            false,
        );
        tree.button(
            ID_DRAWER_CLOSE,
            Layout::drawer_close_rect(state.find_bar_open),
            "Close /home Browser",
            true,
            false,
        );
        let drawer_val = format!(
            "{} files (scroll {})",
            state.home_files.len(),
            state.drawer_scroll
        );
        tree.scrollarea(
            ID_DRAWER_SCROLL,
            Layout::drawer_list_rect(state.find_bar_open),
            "Home Files List",
            &drawer_val,
        );
        let vis = state
            .home_files
            .len()
            .saturating_sub(state.drawer_scroll)
            .min(MAX_DRAWER_ROWS);
        for row in 0..vis {
            let entry = &state.home_files[state.drawer_scroll + row];
            let val = format!("{} B", entry.size);
            let selected = doc.path.as_deref() == Some(entry.path.as_str());
            tree.list_item_in(
                ID_DRAWER_FILE_BASE + row as u32,
                ID_DRAWER_SCROLL,
                Layout::drawer_row_rect(state.find_bar_open, row),
                &entry.name,
                &val,
                selected,
            );
        }
    }

    // 5. Active Editor Document (`Role::Document`, `CAP_SET_VALUE | CAP_SCROLL`)
    let doc_label = format!("Editor: {}", doc.title);
    let preview = safe_document_preview(&doc.text);
    tree.document(
        ID_EDITOR_DOC,
        Layout::editor_panel_rect(state.find_bar_open, state.open_drawer_open),
        &doc_label,
        &preview,
        state.focus == FocusTarget::Editor,
    );

    // 6. Status bar
    let safe_status = if line_looks_sensitive(&state.status_msg) {
        "[REDACTED]"
    } else {
        state.status_msg.as_str()
    };
    tree.label_val(
        ID_STATUS_LEFT,
        Layout::status_left_rect(),
        "Status",
        safe_status,
    );
    tree.label_val(
        ID_STATUS_RIGHT,
        Layout::status_right_rect(),
        "Editor Info",
        &state.status_right_text(),
    );

    tree
}

/// Build a semantic tree snapshot for `dispatch_action_logged` / `dispatch_semantic_act_logged`,
/// marking the target node `ST_SECRET` if `raw_arg` contains credentials/secrets so automatic
/// agent log records never retain sensitive text.
pub fn build_semantic_tree_for_dispatch(
    state: &CodePadState,
    node_id: u32,
    raw_arg: &str,
) -> SemanticTree {
    let base = build_semantic_tree(state);
    if !line_looks_sensitive(raw_arg) {
        return base;
    }
    let mut masked = SemanticTree::new();
    for n in base.nodes() {
        let st = if n.id == node_id {
            n.states | ST_SECRET
        } else {
            n.states
        };
        masked.push_child(
            n.id,
            n.parent_id,
            n.role,
            st,
            n.rect,
            &n.label,
            if (st & ST_SECRET) != 0 { "" } else { &n.value },
        );
    }
    masked
}

fn scroll_editor_arg(state: &mut CodePadState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let vis = Layout::visible_rows(state.find_bar_open);
    let rows = state.visual_rows_for_active().len();
    let max_s = rows.saturating_sub(vis);
    if verb_eq(s, "up") {
        state.scroll_editor(-3);
    } else if verb_eq(s, "down") {
        state.scroll_editor(3);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_editor(-(vis.saturating_sub(1).max(1) as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_editor(vis.saturating_sub(1).max(1) as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        state.doc_mut().scroll_y = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        state.doc_mut().scroll_y = max_s;
    } else if let Some(next) = parse_adjust_delta(s, state.doc().scroll_y as i32, 3, 0, max_s as i32) {
        state.doc_mut().scroll_y = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    let cur = state.doc().scroll_y;
    state.set_status(format!("Editor scroll line {}/{}", cur + 1, rows.max(1)), false);
    SemanticOutcome::Ok
}

fn scroll_drawer_arg(state: &mut CodePadState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = state.home_files.len().saturating_sub(MAX_DRAWER_ROWS);
    if verb_eq(s, "up") {
        state.scroll_drawer(-1);
    } else if verb_eq(s, "down") {
        state.scroll_drawer(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_drawer(-(MAX_DRAWER_ROWS as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_drawer(MAX_DRAWER_ROWS as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        state.drawer_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        state.drawer_scroll = max_s;
    } else if let Some(next) =
        parse_adjust_delta(s, state.drawer_scroll as i32, 1, 0, max_s as i32)
    {
        state.drawer_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.set_status(
        format!("Drawer scroll {}/{}", state.drawer_scroll, max_s),
        false,
    );
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string on `NID_APP_CTL`.
pub fn execute_command(
    state: &mut CodePadState,
    raw: &str,
    env: &SemanticEnv<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "tab.new") {
        state.new_tab();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab.select") {
        let target = parse_kv_arg(args, "tab")
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or(args.trim());
        if target.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(target, "next") {
            state.next_tab();
            return SemanticOutcome::Ok;
        }
        if verb_eq(target, "prev") {
            state.prev_tab();
            return SemanticOutcome::Ok;
        }
        if let Ok(idx) = target.parse::<usize>() {
            return if state.select_tab(idx) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            };
        }
        if let Some(pos) = state
            .tabs
            .iter()
            .position(|t| t.title.eq_ignore_ascii_case(target))
        {
            state.select_tab(pos);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }

    if verb_eq(verb, "tab.close") {
        let idx = if args.trim().is_empty() {
            state.active_tab
        } else if let Ok(n) = args.trim().parse::<usize>() {
            n
        } else {
            return SemanticOutcome::Unsupported;
        };
        return if state.close_tab(idx) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        };
    }

    if verb_eq(verb, "file.open") {
        let path = parse_kv_arg(args, "path").unwrap_or(args.trim());
        if path.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let resolved = if path.starts_with('/') {
            String::from(path)
        } else {
            format!("/home/{}", sanitize_home_filename(path))
        };
        effects.open_path = Some(resolved.clone());
        state.set_status(format!("Opening {resolved}"), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "file.save") {
        let path_arg = parse_kv_arg(args, "path").unwrap_or(args.trim());
        if !path_arg.is_empty() {
            let resolved = if path_arg.starts_with('/') {
                String::from(path_arg)
            } else {
                format!("/home/{}", sanitize_home_filename(path_arg))
            };
            let name = String::from(resolved.rsplit('/').next().unwrap_or("untitled.txt"));
            let lang = Language::from_filename(&name);
            let doc = state.doc_mut();
            doc.path = Some(resolved);
            doc.title = name;
            doc.language = lang;
        }
        effects.save_active = true;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "file.drawer") {
        let a = args.trim();
        if verb_eq(a, "refresh") {
            effects.refresh_home = true;
            state.set_status("Refreshed /home listing", false);
            return SemanticOutcome::Ok;
        }
        let desired = if a.is_empty() || verb_eq(a, "toggle") {
            !state.open_drawer_open
        } else if verb_eq(a, "on") || verb_eq(a, "open") {
            true
        } else if verb_eq(a, "off") || verb_eq(a, "close") {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if state.open_drawer_open != desired {
            state.toggle_open_drawer();
        }
        if state.open_drawer_open {
            effects.refresh_home = true;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.set") {
        state.focus = FocusTarget::Editor;
        state.replace_document_text(args);
        let title = state.doc().title.clone();
        let bytes = state.doc().text.len();
        state.set_status(format!("Updated {title} ({bytes} B)"), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.insert") {
        if args.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.focus = FocusTarget::Editor;
        state.insert_str_editor(args);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.append") {
        if args.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.focus = FocusTarget::Editor;
        state.move_doc_end(false);
        state.insert_str_editor(args);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.clear") {
        state.focus = FocusTarget::Editor;
        state.replace_document_text("");
        state.set_status("Cleared active document", false);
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

    if verb_eq(verb, "copy") {
        let txt = state.copy_text();
        state.set_status(format!("Copied {} byte(s)", txt.len()), false);
        effects.copy_text = Some(txt);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cut") {
        if let Some(txt) = state.cut_text() {
            effects.copy_text = Some(txt);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "paste") {
        if let Some(clip) = env.clipboard_text {
            state.paste_text(clip);
        } else {
            state.set_status("Clipboard is empty", true);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "select.all") {
        state.focus = FocusTarget::Editor;
        state.select_all();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "goto") {
        let a = args.trim();
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let (ln, col) = if let Some(l_str) = parse_kv_arg(a, "line") {
            let Ok(l) = l_str.parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            let c = parse_kv_arg(a, "col")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(1);
            (l, c)
        } else if let Some((l_s, c_s)) = a.split_once(':') {
            let (Ok(l), Ok(c)) = (l_s.trim().parse::<usize>(), c_s.trim().parse::<usize>()) else {
                return SemanticOutcome::Unsupported;
            };
            (l, c)
        } else if let Ok(l) = a.parse::<usize>() {
            (l, 1)
        } else {
            return SemanticOutcome::Unsupported;
        };
        if ln == 0 || col == 0 {
            return SemanticOutcome::Unsupported;
        }
        state.goto_line_col(ln, col);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "cursor") {
        let a = args.trim();
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.focus = FocusTarget::Editor;
        if let Some(l_str) = parse_kv_arg(a, "line") {
            let Ok(l) = l_str.parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            let c = parse_kv_arg(a, "col")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(1);
            if l == 0 || c == 0 {
                return SemanticOutcome::Unsupported;
            }
            state.goto_line_col(l, c);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "start") || verb_eq(a, "top") {
            state.move_doc_start(false);
        } else if verb_eq(a, "end") || verb_eq(a, "bottom") {
            state.move_doc_end(false);
        } else if verb_eq(a, "home") || verb_eq(a, "line_start") {
            state.move_home(false);
        } else if verb_eq(a, "line_end") {
            state.move_end(false);
        } else if verb_eq(a, "up") {
            state.move_vertical(-1, false);
        } else if verb_eq(a, "down") {
            state.move_vertical(1, false);
        } else if verb_eq(a, "left") {
            state.move_left(false);
        } else if verb_eq(a, "right") {
            state.move_right(false);
        } else if verb_eq(a, "page_up") || verb_eq(a, "pageup") {
            state.page_move(true, false);
        } else if verb_eq(a, "page_down") || verb_eq(a, "pagedown") {
            state.page_move(false, false);
        } else {
            return SemanticOutcome::Unsupported;
        }
        let (ln, col) = state.doc().cursor_line_col();
        state.set_status(format!("Cursor at Ln {ln}, Col {col}"), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "find.bar") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_find_bar();
        } else if verb_eq(a, "on") || verb_eq(a, "open") {
            state.open_find_bar(false);
        } else if verb_eq(a, "off") || verb_eq(a, "close") {
            state.close_find_bar();
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "find") {
        let q = parse_kv_arg(args, "q")
            .or_else(|| parse_kv_arg(args, "query"))
            .unwrap_or(args.trim());
        state.open_find_bar(false);
        state.set_find_query(q);
        if !state.find_matches.is_empty() {
            state.find_next();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "find.next") {
        if !state.find_bar_open {
            state.open_find_bar(false);
        }
        state.find_next();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "replace.set") {
        if !state.find_bar_open {
            state.open_find_bar(true);
        }
        state.set_replace_query(args);
        state.set_status("Updated Replace text", false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "replace") {
        if let Some(q) = parse_kv_arg(args, "query") {
            state.open_find_bar(false);
            state.set_find_query(q);
        }
        if let Some(r) = parse_kv_arg(args, "with").or_else(|| parse_kv_arg(args, "replace")) {
            state.set_replace_query(r);
        }
        state.replace_current();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "replace.all") {
        if let Some(q) = parse_kv_arg(args, "query") {
            state.open_find_bar(false);
            state.set_find_query(q);
        }
        if let Some(r) = parse_kv_arg(args, "with").or_else(|| parse_kv_arg(args, "replace")) {
            state.set_replace_query(r);
        }
        state.replace_all();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "wrap") {
        let a = args.trim();
        let next = if a.is_empty() || verb_eq(a, "toggle") {
            !state.word_wrap
        } else if verb_eq(a, "on") || verb_eq(a, "true") || a == "1" {
            true
        } else if verb_eq(a, "off") || verb_eq(a, "false") || a == "0" {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if state.word_wrap != next {
            state.toggle_word_wrap();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "lang") {
        let a = parse_kv_arg(args, "lang").unwrap_or(args.trim());
        if a.is_empty() || verb_eq(a, "next") {
            state.cycle_language();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "prev") {
            let prev = state.doc().language.prev();
            state.set_language(prev);
            return SemanticOutcome::Ok;
        }
        let Some(lang) = Language::from_name(a) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_language(lang);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        return scroll_editor_arg(state, args);
    }

    if verb_eq(verb, "drawer.scroll") {
        return scroll_drawer_arg(state, args);
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        state.set_status(
            format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", ")),
            false,
        );
        state
            .sem_log
            .log_state(0, "cmd.help", "codepad", "listed commands");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(state);
        state.set_status(
            format!(
                "Schema v3: {} commands ({} bytes JSON)",
                COMMANDS.len(),
                json.len()
            ),
            false,
        );
        state.sem_log.log_state(
            0,
            "cmd.schema",
            "codepad",
            &format!("{} cmds {}B", COMMANDS.len(), json.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let d = state.doc();
        let (ln, col) = d.cursor_line_col();
        let title = d.title.clone();
        let lang = d.language.label();
        let bytes = d.text.len();
        let log_tail = state.sem_log.summary_text();
        let msg = if log_tail.is_empty() {
            format!(
                "{title} ({lang}, {bytes}B) Ln {ln}:{col} | {} tabs | matches={}",
                state.tabs.len(),
                state.find_matches.len()
            )
        } else {
            format!(
                "{title} ({lang}) Ln {ln}:{col} | {} tabs | log: {log_tail}",
                state.tabs.len()
            )
        };
        state.set_status(msg, false);
        state
            .sem_log
            .log_state(0, "cmd.status", "codepad", "reported status");
        return SemanticOutcome::Ok;
    }

    let safe_verb = if line_looks_sensitive(raw) {
        "[REDACTED]"
    } else {
        verb
    };
    state
        .sem_log
        .log_error(0, NID_APP_CTL, "cmd.unknown", safe_verb, "unknown command");
    SemanticOutcome::Unsupported
}

/// Handle a direct `OP_SEMANTIC_ACT` covering all 8 `SemanticAction` variants.
pub fn handle_semantic_act(
    state: &mut CodePadState,
    node_id: u32,
    action: SemanticAction<'_>,
    env: &SemanticEnv<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd, env, effects)
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                execute_command(state, "status", env, effects)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            SemanticAction::Toggle => {
                state.toggle_word_wrap();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                scroll_editor_arg(state, arg)
            }
        };
    }

    // 1. Visible document tabs
    let (start, end) = state.visible_tab_range();
    let vis_tabs = end - start;
    if (ID_TAB_BASE..ID_TAB_BASE + MAX_VISIBLE_TABS as u32).contains(&node_id) {
        let slot = (node_id - ID_TAB_BASE) as usize;
        if slot >= vis_tabs {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.select_tab(start + slot);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 2. Per-tab close buttons
    if (ID_TAB_CLOSE_BASE..ID_TAB_CLOSE_BASE + MAX_VISIBLE_TABS as u32).contains(&node_id) {
        let slot = (node_id - ID_TAB_CLOSE_BASE) as usize;
        if slot >= vis_tabs {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Invoke => {
                state.close_tab(start + slot);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 3. New tab & Toolbar controls
    match node_id {
        ID_TAB_NEW | ID_BTN_NEW => {
            return match action {
                SemanticAction::Invoke => {
                    state.new_tab();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_OPEN => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.toggle_open_drawer();
                    if state.open_drawer_open {
                        effects.refresh_home = true;
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_SAVE => {
            return match action {
                SemanticAction::Invoke => {
                    effects.save_active = true;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_UNDO => {
            return match action {
                SemanticAction::Invoke => {
                    state.undo();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_REDO => {
            return match action {
                SemanticAction::Invoke => {
                    state.redo();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_FIND => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.toggle_find_bar();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_CHK_WRAP => {
            return match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    state.toggle_word_wrap();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_LANG => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.cycle_language();
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => {
                    let s = arg.trim();
                    if let Some(lang) = Language::from_name(s) {
                        state.set_language(lang);
                        SemanticOutcome::Ok
                    } else if verb_eq(s, "inc") || verb_eq(s, "next") || s == "+1" {
                        state.cycle_language();
                        SemanticOutcome::Ok
                    } else if verb_eq(s, "dec") || verb_eq(s, "prev") || s == "-1" {
                        let prev = state.doc().language.prev();
                        state.set_language(prev);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_COPY => {
            return match action {
                SemanticAction::Invoke => {
                    let txt = state.copy_text();
                    state.set_status(format!("Copied {} byte(s)", txt.len()), false);
                    effects.copy_text = Some(txt);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_PASTE => {
            return match action {
                SemanticAction::Invoke => {
                    if let Some(clip) = env.clipboard_text {
                        state.paste_text(clip);
                    } else {
                        state.set_status("Clipboard is empty", true);
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        _ => {}
    }

    // 4. Find & Replace bar (only active when find_bar_open)
    if state.find_bar_open {
        match node_id {
            ID_INPUT_FIND => {
                return match action {
                    SemanticAction::SetValue(val) => {
                        state.focus = FocusTarget::FindInput;
                        state.set_find_query(val);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Focus | SemanticAction::Invoke => {
                        state.focus = FocusTarget::FindInput;
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_INPUT_REPLACE => {
                return match action {
                    SemanticAction::SetValue(val) => {
                        state.focus = FocusTarget::ReplaceInput;
                        state.set_replace_query(val);
                        state.set_status("Updated Replace text", false);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Focus | SemanticAction::Invoke => {
                        state.focus = FocusTarget::ReplaceInput;
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_BTN_FIND_NEXT => {
                return match action {
                    SemanticAction::Invoke => {
                        state.find_next();
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_BTN_REPLACE => {
                return match action {
                    SemanticAction::Invoke => {
                        state.replace_current();
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_BTN_REPLACE_ALL => {
                return match action {
                    SemanticAction::Invoke => {
                        state.replace_all();
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_BTN_FIND_CLOSE => {
                return match action {
                    SemanticAction::Invoke => {
                        state.close_find_bar();
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            _ => {}
        }
    }

    // 5. /home file browser drawer (only active when open_drawer_open)
    if state.open_drawer_open {
        match node_id {
            ID_DRAWER_REFRESH => {
                return match action {
                    SemanticAction::Invoke => {
                        effects.refresh_home = true;
                        state.set_status("Refreshed /home listing", false);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_DRAWER_CLOSE => {
                return match action {
                    SemanticAction::Invoke => {
                        state.open_drawer_open = false;
                        state.ensure_cursor_visible();
                        state.set_status("Closed /home browser", false);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_DRAWER_SCROLL => {
                return match action {
                    SemanticAction::Focus => SemanticOutcome::Ok,
                    SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                        scroll_drawer_arg(state, arg)
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            _ if (ID_DRAWER_FILE_BASE..ID_DRAWER_FILE_BASE + MAX_DRAWER_ROWS as u32)
                .contains(&node_id) =>
            {
                let row = (node_id - ID_DRAWER_FILE_BASE) as usize;
                let idx = state.drawer_scroll + row;
                let Some(entry) = state.home_files.get(idx) else {
                    return SemanticOutcome::NotFound;
                };
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        effects.open_path = Some(entry.path.clone());
                        state.set_status(format!("Opening {}", entry.path), false);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                        scroll_drawer_arg(state, arg)
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            _ => {}
        }
    }

    // 6. Active Editor Document (`Role::Document`, `CAP_SET_VALUE | CAP_SCROLL`)
    if node_id == ID_EDITOR_DOC {
        return match action {
            SemanticAction::SetValue(val) => {
                state.focus = FocusTarget::Editor;
                state.replace_document_text(val);
                let title = state.doc().title.clone();
                let bytes = state.doc().text.len();
                state.set_status(format!("Updated {title} ({bytes} B)"), false);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusTarget::Editor;
                let title = state.doc().title.clone();
                state.set_status(format!("Focused editor ({title})"), false);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                scroll_editor_arg(state, arg)
            }
            SemanticAction::Command(cmd) => execute_command(state, cmd, env, effects),
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 7. Read-only nodes present in the current tree return Unsupported
    if build_semantic_tree(state).find(node_id).is_some() {
        return SemanticOutcome::Unsupported;
    }

    SemanticOutcome::NotFound
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{DiskFileEntry, WIN_H, WIN_W};
    use crate::highlight::Language;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role,
        SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_SELECTED,
    };

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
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
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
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
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => return Err(format!("unescaped ctrl {} at {}", c, self.i)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser { b: s.as_bytes(), i: 0 };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_valid_v3_in_all_ui_configurations() {
        let mut st = CodePadState::new(None);
        // Default view
        let t0 = build_semantic_tree(&st);
        t0.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t0.len(), 21);
        assert_eq!(t0.find(NID_APP_CTL).unwrap().label, "CodePad Control");
        assert_eq!(t0.find(ID_EDITOR_DOC).unwrap().role, Role::Document);
        assert_ne!(t0.find(ID_TAB_BASE).unwrap().states & ST_SELECTED, 0);
        assert!(t0.find(ID_STATUS_LEFT).is_some());
        assert!(t0.find(ID_STATUS_RIGHT).is_some());

        // With Find & Replace bar open + /home file drawer open + 7 tabs
        st.open_find_bar(false);
        st.set_find_query("let");
        st.home_files.push(DiskFileEntry {
            name: String::from("sample.txt"),
            path: String::from("/home/sample.txt"),
            size: 64,
        });
        st.home_files.push(DiskFileEntry {
            name: String::from("hello.rs"),
            path: String::from("/home/hello.rs"),
            size: 512,
        });
        st.toggle_open_drawer();
        for _ in 0..4 {
            st.new_tab();
        }
        let t1 = build_semantic_tree(&st);
        t1.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t1.find(ID_INPUT_FIND).is_some());
        assert!(t1.find(ID_INPUT_REPLACE).is_some());
        assert_eq!(t1.find(ID_DRAWER_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(t1.find(ID_DRAWER_FILE_BASE).unwrap().parent_id, ID_DRAWER_SCROLL);
    }

    #[test]
    fn semantic_actions_drive_tabs_toolbar_wrap_lang_scroll_and_document() {
        let mut st = CodePadState::new(None);
        let env = SemanticEnv {
            clipboard_text: Some("CLIP_SNIPPET"),
        };
        let mut eff = SemanticEffects::default();

        // Select second tab (notes.md)
        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_BASE + 1, SemanticAction::Select, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_tab, 1);
        assert_eq!(st.doc().title, "notes.md");

        // Toggle Word Wrap checkbox
        assert!(!st.word_wrap);
        assert_eq!(
            handle_semantic_act(&mut st, ID_CHK_WRAP, SemanticAction::Toggle, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.word_wrap);
        let tree = build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(tree.find(ID_CHK_WRAP).unwrap().states & ST_CHECKED, 0);

        // Cycle language via Invoke & Adjust
        let prev_lang = st.doc().language;
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_LANG, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().language, prev_lang.next());
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_LANG, SemanticAction::Adjust("dec"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().language, prev_lang);
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_LANG, SemanticAction::Adjust("rust"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().language, Language::Rust);

        // Scroll editor via Scroll & Adjust
        let mut big = String::new();
        for i in 1..=50 {
            big.push_str(&format!("line {i}\n"));
        }
        assert_eq!(
            handle_semantic_act(&mut st, ID_EDITOR_DOC, SemanticAction::SetValue(&big), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_EDITOR_DOC, SemanticAction::Scroll("top"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().scroll_y, 0);
        assert_eq!(
            handle_semantic_act(&mut st, ID_EDITOR_DOC, SemanticAction::Scroll("down"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().scroll_y, 3);
        assert_eq!(
            handle_semantic_act(&mut st, ID_EDITOR_DOC, SemanticAction::Adjust("bottom"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.doc().scroll_y > 3);

        // SetValue on Role::Document + Undo + Redo + Save + Copy + Paste
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_EDITOR_DOC,
                SemanticAction::SetValue("fn alpha() {}\nfn alpha() {}"),
                &env,
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().text, "fn alpha() {}\nfn alpha() {}");
        assert!(st.doc().dirty);

        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_PASTE, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.doc().text.ends_with("CLIP_SNIPPET"));

        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_UNDO, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().text, "fn alpha() {}\nfn alpha() {}");

        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_REDO, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.doc().text.ends_with("CLIP_SNIPPET"));

        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_SAVE, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.save_active);

        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_COPY, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.copy_text.is_some());
    }

    #[test]
    fn semantic_find_replace_and_home_drawer_actions_work_end_to_end() {
        let mut st = CodePadState::new(None);
        st.replace_document_text("foo 1 foo 2 foo 3");
        st.doc_mut().cursor = 0;
        let env = SemanticEnv::default();
        let mut eff = SemanticEffects::default();

        // Hidden Find input returns NotFound before opening Find bar
        assert_eq!(
            handle_semantic_act(&mut st, ID_INPUT_FIND, SemanticAction::Focus, &env, &mut eff),
            SemanticOutcome::NotFound
        );

        // Open Find bar via toolbar button
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_FIND, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.find_bar_open);

        // Set Find & Replace values and run Replace All
        assert_eq!(
            handle_semantic_act(&mut st, ID_INPUT_FIND, SemanticAction::SetValue("foo"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.find_matches.len(), 3);
        let t_find = build_semantic_tree(&st);
        t_find.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(t_find.find(ID_INPUT_FIND).unwrap().states & ST_FOCUSED, 0);

        assert_eq!(
            handle_semantic_act(&mut st, ID_INPUT_REPLACE, SemanticAction::SetValue("bar"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_REPLACE_ALL, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().text, "bar 1 bar 2 bar 3");

        // Open /home drawer, scroll drawer, and pick a file
        for i in 0..18 {
            st.home_files.push(DiskFileEntry {
                name: format!("demo_{i:02}.py"),
                path: format!("/home/demo_{i:02}.py"),
                size: 42 + i as u64,
            });
        }
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_OPEN, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.refresh_home);
        assert_eq!(
            handle_semantic_act(&mut st, ID_DRAWER_SCROLL, SemanticAction::Scroll("down"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.drawer_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut st, ID_DRAWER_SCROLL, SemanticAction::Scroll("top"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.drawer_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut st, ID_DRAWER_FILE_BASE, SemanticAction::Select, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(eff.open_path.as_deref(), Some("/home/demo_00.py"));

        // Read-only status bar returns Unsupported; bogus ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut st, ID_STATUS_LEFT, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, 9999, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn nid_app_ctl_commands_and_set_value_fallback_cover_all_editor_features() {
        let mut st = CodePadState::new(None);
        let env = SemanticEnv {
            clipboard_text: Some("PASTED"),
        };
        let mut eff = SemanticEffects::default();

        // Tab commands + SetValue fallback
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab.new"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tabs.len(), 4);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("tab.select 0"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_tab, 0);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab.select next"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_tab, 1);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab.select prev"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_tab, 0);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab.close 3"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tabs.len(), 3);

        // Doc edits, goto, cursor, undo/redo, copy/cut/paste, select.all
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("doc.set alpha\nbeta\ngamma"),
                &env,
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().text, "alpha\nbeta\ngamma");
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("goto 2:3"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().cursor_line_col(), (2, 3));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("doc.insert _X_"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.doc().text.contains("be_X_ta"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("doc.append !"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.doc().text.ends_with("gamma!"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("cursor start"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().cursor_line_col(), (1, 1));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("cursor down"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().cursor_line_col().0, 2);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("paste"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.doc().text.contains("PASTED"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("undo"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("redo"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("select.all"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("copy"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.copy_text.is_some());

        // Find / replace / wrap / lang / file / help / schema / status
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("doc.set one two one"),
                &env,
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("find one"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.find_matches.len(), 2);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("replace.set ONE"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("replace.all"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().text, "ONE two ONE");
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("find.bar off"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(!st.find_bar_open);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("wrap on"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.word_wrap);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("lang python"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().language, Language::Python);

        eff = SemanticEffects::default();
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("file.open /home/x.rs"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(eff.open_path.as_deref(), Some("/home/x.rs"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("file.save /home/out.py"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.save_active);
        assert_eq!(st.doc().path.as_deref(), Some("/home/out.py"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("file.drawer on"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.open_drawer_open);
        assert!(eff.refresh_home);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("goto"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("status"), &env, &mut eff),
            SemanticOutcome::Ok
        );

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown_verb", "goto 0:0", "lang cobol", "wrap maybe", "cursor sideways"] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad), &env, &mut eff),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&st).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn document_semantic_preview_redacts_secrets_and_stays_bounded() {
        let mut st = CodePadState::new(None);
        st.doc_mut().language = Language::Toml;
        let secret_doc = "\
# Service Config
API_KEY = \"sk_live_SUPERSECRET_99999\"
password = \"hunter2_do_not_leak\"
token: eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJhZG1pbiJ9.sig123456
host = \"localhost\"
";
        let env = SemanticEnv::default();
        let mut eff = SemanticEffects::default();
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_EDITOR_DOC,
                SemanticAction::SetValue(secret_doc),
                &env,
                &mut eff,
            ),
            SemanticOutcome::Ok
        );

        let tree = build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let doc_node = tree.find(ID_EDITOR_DOC).unwrap();
        assert!(doc_node.value.len() <= VALUE_MAX);
        assert!(!doc_node.value.contains("SUPERSECRET"));
        assert!(!doc_node.value.contains("hunter2"));
        assert!(!doc_node.value.contains("eyJhbGci"));
        assert!(doc_node.value.contains("[REDACTED]"));
        let status_node = tree.find(ID_STATUS_LEFT).unwrap();
        assert!(!status_node.value.contains("SUPERSECRET"));
        assert!(!status_node.value.contains("hunter2"));
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut st = CodePadState::new(None);
        let env = SemanticEnv::default();
        let mut eff = SemanticEffects::default();
        let tree = build_semantic_tree_for_dispatch(&st, NID_APP_CTL, "goto 3:1");

        let mut logger = core::mem::replace(
            &mut st.sem_log,
            app_semantic::SemanticLogger::new("codepad"),
        );
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("goto 3:1")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut st, nid, act, &env, &mut eff),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "CodePad Control");
        assert_eq!(st.doc().cursor_line_col(), (3, 1));

        assert_logger_bounded_and_redacted(&mut logger);
        st.sem_log = logger;
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let st = CodePadState::new(None);
        let json = schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"codepad\""));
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
            "checked-in semantic.schema.json must match schema_json(&default_state)"
        );
    }

    #[test]
    fn semantic_fingerprint_changes_on_state_updates_and_tab_close_works() {
        let mut st = CodePadState::new(None);
        let t0 = build_semantic_tree(&st);
        t0.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let fp0 = t0.fingerprint();

        let env = SemanticEnv::default();
        let mut eff = SemanticEffects::default();
        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_CLOSE_BASE + 1, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tabs.len(), 2);

        let t1 = build_semantic_tree(&st);
        t1.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(fp0, t1.fingerprint());

        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_NEW, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tabs.len(), 3);
        let t2 = build_semantic_tree(&st);
        t2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(t1.fingerprint(), t2.fingerprint());
    }
}
