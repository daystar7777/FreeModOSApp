#![cfg_attr(not(target_os = "none"), allow(dead_code))]
//! OS-native Semantic Control v3 tree builder, `NID_APP_CTL` command catalog,
//! declarative JSON schema generator, and direct `OP_SEMANTIC_ACT` dispatcher
//! for ClipTray. Compiles on BOTH host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_INVOKE,
    CAP_SCROLL, CAP_SELECT, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_INTERACTIVE, ST_SECRET,
    ST_SELECTED, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    apply_transform, format_bytes, looks_like_secret, plural_s, wrap_lines, ClipTrayEngine,
    FilterTab, SortMode, StatusTone, TransformKind,
};
use crate::layout::{self, PREVIEW_MAX_COLS, PREVIEW_VISIBLE_LINES, VISIBLE_ROWS};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved by app_semantic)
// 10..29: Filter tabs
pub const NODE_TAB_ALL: u32 = 10;
pub const NODE_TAB_PINNED: u32 = 11;
pub const NODE_TAB_CODE: u32 = 12;
pub const NODE_TAB_URLS: u32 = 13;
pub const NODE_TAB_CMDS: u32 = 14;
pub const NODE_TAB_TEXT: u32 = 15;

// 30..59: Toolbar, inspector, and composer action controls
pub const NODE_BTN_SEARCH_CLEAR: u32 = 30;
pub const NODE_CHK_LIVE_POLL: u32 = 31;
pub const NODE_BTN_CAPTURE: u32 = 32;
pub const NODE_BTN_NEW_CLIP: u32 = 33;
pub const NODE_BTN_CLEAR: u32 = 34;
pub const NODE_BTN_SORT: u32 = 35;

pub const NODE_BTN_XFORM_TRIM: u32 = 40;
pub const NODE_BTN_XFORM_UPPER: u32 = 41;
pub const NODE_BTN_XFORM_LOWER: u32 = 42;
pub const NODE_BTN_XFORM_1LINE: u32 = 43;
pub const NODE_BTN_EDIT: u32 = 44;
pub const NODE_BTN_COPY: u32 = 45;
pub const NODE_BTN_PIN: u32 = 46;
pub const NODE_BTN_DELETE: u32 = 47;
pub const NODE_BTN_PREVIEW_UP: u32 = 48;
pub const NODE_BTN_PREVIEW_DOWN: u32 = 49;

pub const NODE_CHK_COMPOSE_PIN: u32 = 50;
pub const NODE_BTN_COMPOSE_SAVE_COPY: u32 = 51;
pub const NODE_BTN_COMPOSE_SAVE: u32 = 52;
pub const NODE_BTN_COMPOSE_CANCEL: u32 = 53;

// 60..79: Text inputs
pub const NODE_INPUT_SEARCH: u32 = 60;
pub const NODE_INPUT_COMPOSE: u32 = 61;

// 80..119: Clipboard history ScrollArea container, visible rows, and row pin checkboxes
pub const NODE_LIST_CLIPS: u32 = 80;
pub const NODE_ROW_BASE: u32 = 81; // 81..=87
pub const NODE_ROW_PIN_BASE: u32 = 91; // 91..=97

// 120..139: Readouts, inspector preview document, and status bar
pub const NODE_READOUT_COUNT: u32 = 120;
pub const NODE_READOUT_DETAIL_HEADER: u32 = 121;
pub const NODE_READOUT_DETAIL_META: u32 = 122;
pub const NODE_DOC_PREVIEW: u32 = 123;
pub const NODE_STATUS: u32 = 125;
pub const NODE_STORAGE_SUMMARY: u32 = 126;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<all|pinned|code|urls|commands|text>",
        summary: "Switch clipboard category filter tab",
    },
    CommandSpec {
        verb: "sort",
        args: "<recent|pinned|used|next>",
        summary: "Set or cycle clip history sort mode",
    },
    CommandSpec {
        verb: "search",
        args: "<QUERY>",
        summary: "Filter clipboard history by substring query",
    },
    CommandSpec {
        verb: "search.clear",
        args: "",
        summary: "Clear active clipboard search filter",
    },
    CommandSpec {
        verb: "select",
        args: "<slot|id=<ID>|next|prev|first|last>",
        summary: "Select clip by visible slot, clip ID, or step",
    },
    CommandSpec {
        verb: "copy",
        args: "[slot|id=<ID>]",
        summary: "Restore selected or specified clip to clipboard",
    },
    CommandSpec {
        verb: "paste",
        args: "[slot|id=<ID>]",
        summary: "Restore selected or specified clip to system clipboard",
    },
    CommandSpec {
        verb: "transform",
        args: "<trim|upper|lower|1line>",
        summary: "Copy transformed selected clip to clipboard",
    },
    CommandSpec {
        verb: "pin",
        args: "[id=<ID>|on|off|toggle]",
        summary: "Pin, unpin, or toggle selected/specified clip",
    },
    CommandSpec {
        verb: "delete",
        args: "[id=<ID>]",
        summary: "Delete selected or specified clip from history",
    },
    CommandSpec {
        verb: "add",
        args: "[pin=1] <TEXT>",
        summary: "Add a new snippet directly to clipboard history",
    },
    CommandSpec {
        verb: "capture",
        args: "",
        summary: "Capture current FreeModOS system clipboard now",
    },
    CommandSpec {
        verb: "poll",
        args: "<on|off|toggle>",
        summary: "Resume, pause, or toggle live clipboard polling",
    },
    CommandSpec {
        verb: "clear",
        args: "[confirm|cancel]",
        summary: "Clear unpinned clips (two-step or confirmed)",
    },
    CommandSpec {
        verb: "compose.new",
        args: "",
        summary: "Open snippet composer for a new clip",
    },
    CommandSpec {
        verb: "compose.edit",
        args: "",
        summary: "Edit selected clip in snippet composer",
    },
    CommandSpec {
        verb: "compose.set",
        args: "<TEXT>",
        summary: "Update draft text in snippet composer",
    },
    CommandSpec {
        verb: "compose.pin",
        args: "<on|off|toggle>",
        summary: "Toggle pin-on-save in snippet composer",
    },
    CommandSpec {
        verb: "compose.save",
        args: "[copy]",
        summary: "Save composer snippet (optionally restoring to clipboard)",
    },
    CommandSpec {
        verb: "compose.cancel",
        args: "",
        summary: "Cancel snippet composer and return to inspector",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N>",
        summary: "Scroll clipboard history list",
    },
    CommandSpec {
        verb: "preview.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll selected clip preview pane",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Persist clipboard history to appdata storage",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available ClipTray commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 JSON schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh live clipboard history and log status",
    },
];

/// Side effect returned by `handle_semantic_act` so bare-metal `main.rs` can execute
/// compositor clipboard IPC or VFS persistence while keeping core dispatch pure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    CaptureClipboard,
    RestoreClipboard {
        id: u64,
        payload: String,
    },
    SaveHistory,
}

pub const fn tab_node_id(tab: FilterTab) -> u32 {
    match tab {
        FilterTab::All => NODE_TAB_ALL,
        FilterTab::Pinned => NODE_TAB_PINNED,
        FilterTab::Code => NODE_TAB_CODE,
        FilterTab::Urls => NODE_TAB_URLS,
        FilterTab::Commands => NODE_TAB_CMDS,
        FilterTab::Text => NODE_TAB_TEXT,
    }
}

const fn node_id_to_tab(node_id: u32) -> Option<FilterTab> {
    match node_id {
        NODE_TAB_ALL => Some(FilterTab::All),
        NODE_TAB_PINNED => Some(FilterTab::Pinned),
        NODE_TAB_CODE => Some(FilterTab::Code),
        NODE_TAB_URLS => Some(FilterTab::Urls),
        NODE_TAB_CMDS => Some(FilterTab::Commands),
        NODE_TAB_TEXT => Some(FilterTab::Text),
        _ => None,
    }
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ClipTray.
pub fn schema_json(eng: &ClipTrayEngine) -> String {
    let tree = build_semantic_tree(eng);
    format_schema_json("cliptray", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

pub fn build_semantic_tree(eng: &ClipTrayEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let filtered = eng.filtered_ids();
    let composing = eng.compose.is_some();

    // 0. Reserved Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} clips ({} pin) | {} | {} | poll={}",
        eng.items.len(),
        eng.pinned_count(),
        eng.filter.label(),
        eng.sort.label(),
        if eng.poll_enabled { "on" } else { "paused" }
    );
    tree.app_control(layout::APP_CTL_RECT, "ClipTray Control", &ctl_summary);

    // 1. Toolbar controls
    if looks_like_secret(&eng.query) {
        tree.password(
            NODE_INPUT_SEARCH,
            layout::SEARCH_BOX,
            "Search clipboard history (Secret)",
            eng.search_focused && !composing,
        );
    } else {
        tree.textbox(
            NODE_INPUT_SEARCH,
            layout::SEARCH_BOX,
            "Search clipboard history",
            &eng.query,
            eng.search_focused && !composing,
        );
    }
    if !eng.query.is_empty() {
        tree.button(
            NODE_BTN_SEARCH_CLEAR,
            layout::SEARCH_CLEAR_BTN,
            "Clear Search",
            true,
            false,
        );
    }
    tree.checkbox(
        NODE_CHK_LIVE_POLL,
        layout::BTN_POLL,
        if eng.poll_enabled {
            "Live Poll"
        } else {
            "Live Poll (Paused)"
        },
        eng.poll_enabled,
        true,
    );
    tree.button(
        NODE_BTN_CAPTURE,
        layout::BTN_CAPTURE,
        "Capture Clipboard",
        true,
        false,
    );
    tree.button(
        NODE_BTN_NEW_CLIP,
        layout::BTN_NEW,
        if composing {
            "Back to Inspector"
        } else {
            "New Clip"
        },
        true,
        composing,
    );
    tree.button(
        NODE_BTN_CLEAR,
        layout::BTN_CLEAR,
        if eng.confirm_clear {
            "Confirm Clear"
        } else {
            "Clear Unpinned"
        },
        true,
        eng.confirm_clear,
    );

    // 2. Filter tabs, match counter, and sort button
    for tab in FilterTab::ALL {
        let count = eng.count_for_tab(tab);
        let label = format!("{} ({count})", tab.label());
        tree.tab(
            tab_node_id(tab),
            layout::tab_rect(tab),
            &label,
            eng.filter == tab,
            false,
        );
    }

    let count_val = format!(
        "Showing {} of {} clip{} ({} pinned)",
        filtered.len(),
        eng.items.len(),
        plural_s(eng.items.len()),
        eng.pinned_count()
    );
    tree.label_val(
        NODE_READOUT_COUNT,
        layout::COUNT_LABEL_RECT,
        "Visible Clips",
        &count_val,
    );
    tree.push(
        NODE_BTN_SORT,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT | CAP_ADJUST,
        layout::BTN_SORT,
        eng.sort.label(),
        "",
    );

    // 3. Clipboard history ScrollArea container and visible rows (linked via parent_id)
    let list_val = if filtered.is_empty() {
        String::from("0 matching clips")
    } else {
        format!(
            "{} matching clip{}, scroll {}",
            filtered.len(),
            plural_s(filtered.len()),
            eng.list_scroll
        )
    };
    tree.scrollarea(
        NODE_LIST_CLIPS,
        layout::LIST_PANEL,
        "Clipboard History",
        &list_val,
    );

    if !filtered.is_empty() {
        let start = eng.list_scroll.min(filtered.len().saturating_sub(1));
        let end = (start + VISIBLE_ROWS).min(filtered.len());
        for (slot, &id) in filtered[start..end].iter().enumerate() {
            let Some(item) = eng.get(id) else { continue };
            let display_idx = start + slot + 1;
            let secret = looks_like_secret(&item.text);
            let preview = if secret {
                String::from("[secret redacted]")
            } else {
                item.one_line_preview(36)
            };
            let row_label = format!("#{display_idx} [{}] {preview}", item.kind.badge());
            let mut meta = format!(
                "id:{} {} {}L",
                item.id,
                format_bytes(item.byte_len()),
                item.line_count()
            );
            if item.use_count > 1 {
                meta.push_str(&format!(" {}x", item.use_count));
            }
            if item.pinned {
                meta.push_str(" pinned");
            }
            if eng.active_clip_hash == Some(item.hash) {
                meta.push_str(" active");
            }

            let mut row_st =
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE | CAP_TOGGLE;
            if eng.selected_id == Some(item.id) {
                row_st |= ST_SELECTED;
            }
            if secret {
                // Strictly mark secret/credential clip items with ST_SECRET (clears value!).
                row_st |= ST_SECRET;
            }
            tree.push_child(
                NODE_ROW_BASE + slot as u32,
                NODE_LIST_CLIPS,
                Role::ListItem,
                row_st,
                layout::row_rect(slot),
                &row_label,
                if secret { "" } else { &meta },
            );

            let mut pin_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE;
            if item.pinned {
                pin_st |= ST_CHECKED;
            }
            tree.push_child(
                NODE_ROW_PIN_BASE + slot as u32,
                NODE_LIST_CLIPS,
                Role::Checkbox,
                pin_st,
                layout::row_pin_rect(slot),
                &format!("Pin clip #{display_idx}"),
                "",
            );
        }
    }

    // 4. Right detail pane (Compose mode vs Inspector mode)
    if let Some(comp) = eng.compose.as_ref() {
        let title = match comp.editing_id {
            Some(id) => format!("Edit Clip #{id}"),
            None => String::from("New Clipboard Snippet"),
        };
        tree.heading(NODE_READOUT_DETAIL_HEADER, layout::INSPECTOR_BADGES, &title);
        let meta = format!(
            "{} char{} · Ctrl+S Save & Copy · Esc Cancel",
            comp.buffer.chars().count(),
            plural_s(comp.buffer.chars().count())
        );
        tree.label_val(
            NODE_READOUT_DETAIL_META,
            layout::INSPECTOR_META,
            "Composer",
            &meta,
        );
        if looks_like_secret(&comp.buffer) {
            tree.password(
                NODE_INPUT_COMPOSE,
                layout::COMPOSE_BOX,
                "Snippet Editor (Secret)",
                true,
            );
        } else {
            tree.textbox(
                NODE_INPUT_COMPOSE,
                layout::COMPOSE_BOX,
                "Snippet Editor",
                &comp.buffer,
                true,
            );
        }
        tree.checkbox(
            NODE_CHK_COMPOSE_PIN,
            layout::COMPOSE_PIN_CHECK,
            "Pin favorite snippet",
            comp.pin_on_save,
            true,
        );
        let can_save = !comp.buffer.trim().is_empty();
        tree.button(
            NODE_BTN_COMPOSE_SAVE_COPY,
            layout::BTN_COMPOSE_SAVE_COPY,
            "Save and Copy",
            can_save,
            false,
        );
        tree.button(
            NODE_BTN_COMPOSE_SAVE,
            layout::BTN_COMPOSE_SAVE,
            "Save Clip",
            can_save,
            false,
        );
        tree.button(
            NODE_BTN_COMPOSE_CANCEL,
            layout::BTN_COMPOSE_CANCEL,
            "Cancel Compose",
            true,
            false,
        );
    } else if let Some(item) = eng.selected_item() {
        let mut hdr = format!("#{} {}", item.id, item.kind.label());
        if item.pinned {
            hdr.push_str(" · PINNED");
        }
        if eng.active_clip_hash == Some(item.hash) {
            hdr.push_str(" · IN CLIPBOARD");
        }
        tree.label_val(
            NODE_READOUT_DETAIL_HEADER,
            layout::INSPECTOR_BADGES,
            "Selected Clip",
            &hdr,
        );

        let lines = item.line_count();
        let words = item.word_count();
        let chars = item.char_count();
        let stats = format!(
            "{lines} line{} · {words} word{} · {chars} char{} · {} · Used {}x",
            plural_s(lines),
            plural_s(words),
            plural_s(chars),
            format_bytes(item.byte_len()),
            item.use_count
        );
        tree.label_val(
            NODE_READOUT_DETAIL_META,
            layout::INSPECTOR_META,
            "Clip Stats",
            &stats,
        );

        if looks_like_secret(&item.text) {
            tree.push(
                NODE_DOC_PREVIEW,
                Role::Password,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | ST_SECRET | CAP_SCROLL | CAP_INVOKE,
                layout::PREVIEW_BOX,
                &format!("Selected Clip #{} Preview (Secret)", item.id),
                "",
            );
        } else {
            tree.push(
                NODE_DOC_PREVIEW,
                Role::Document,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_INVOKE,
                layout::PREVIEW_BOX,
                &format!("Selected Clip #{} Preview", item.id),
                &item.text,
            );
        }

        let wrapped = wrap_lines(&item.text, PREVIEW_MAX_COLS);
        if wrapped.len() > PREVIEW_VISIBLE_LINES {
            let max_scroll = wrapped.len().saturating_sub(PREVIEW_VISIBLE_LINES);
            tree.button(
                NODE_BTN_PREVIEW_UP,
                layout::PREVIEW_UP_BTN,
                "Scroll Preview Up",
                eng.preview_scroll > 0,
                false,
            );
            tree.button(
                NODE_BTN_PREVIEW_DOWN,
                layout::PREVIEW_DN_BTN,
                "Scroll Preview Down",
                eng.preview_scroll < max_scroll,
                false,
            );
        }

        tree.button(
            NODE_BTN_XFORM_TRIM,
            layout::BTN_XFORM_TRIM,
            "Copy Trim",
            true,
            false,
        );
        tree.button(
            NODE_BTN_XFORM_UPPER,
            layout::BTN_XFORM_UPPER,
            "Copy UPPER",
            true,
            false,
        );
        tree.button(
            NODE_BTN_XFORM_LOWER,
            layout::BTN_XFORM_LOWER,
            "Copy lower",
            true,
            false,
        );
        tree.button(
            NODE_BTN_XFORM_1LINE,
            layout::BTN_XFORM_1LINE,
            "Copy 1-Line",
            true,
            false,
        );
        tree.button(NODE_BTN_EDIT, layout::BTN_EDIT, "Edit Clip", true, false);
        tree.button(
            NODE_BTN_COPY,
            layout::BTN_COPY,
            "Copy to Clipboard",
            true,
            false,
        );
        tree.push(
            NODE_BTN_PIN,
            Role::Button,
            ST_VISIBLE
                | ST_ENABLED
                | ST_INTERACTIVE
                | CAP_INVOKE
                | CAP_TOGGLE
                | if item.pinned { ST_SELECTED } else { 0 },
            layout::BTN_PIN,
            if item.pinned {
                "Unpin Selected"
            } else {
                "Pin Selected"
            },
            "",
        );
        tree.button(
            NODE_BTN_DELETE,
            layout::BTN_DELETE,
            "Delete Selected",
            true,
            false,
        );
    } else {
        tree.panel(
            NODE_DOC_PREVIEW,
            layout::PREVIEW_BOX,
            "Selected Clip Preview",
            "No clip selected",
        );
    }

    // 5. Status bar readouts (ensure status never echoes raw secrets)
    let safe_status = if looks_like_secret(&eng.status_msg) {
        "[REDACTED]"
    } else {
        eng.status_msg.as_str()
    };
    tree.label_val(NODE_STATUS, layout::STATUS_LEFT_RECT, "Status", safe_status);
    let save_tag = if eng.saved_ok { "Saved" } else { "Memory" };
    let summary = format!(
        "{} clip{} ({} pinned) · Seq #{} · {save_tag}",
        eng.items.len(),
        plural_s(eng.items.len()),
        eng.pinned_count(),
        eng.clipboard_seq
    );
    tree.label_val(
        NODE_STORAGE_SUMMARY,
        layout::STATUS_RIGHT_RECT,
        "History Summary",
        &summary,
    );

    tree
}

/// Build a semantic tree snapshot for `dispatch_action_logged` / `dispatch_semantic_act_logged`,
/// marking the target node `ST_SECRET` whenever `raw_arg` contains credentials/secrets OR the
/// selected/target clip itself is secret so automatic agent logs NEVER contain secret text.
pub fn build_semantic_tree_for_dispatch(
    eng: &ClipTrayEngine,
    node_id: u32,
    raw_arg: &str,
) -> SemanticTree {
    let base = build_semantic_tree(eng);
    let selected_is_secret = eng
        .selected_item()
        .is_some_and(|it| looks_like_secret(&it.text));
    let arg_is_secret = looks_like_secret(raw_arg);
    let targets_selected_secret = selected_is_secret
        && matches!(
            node_id,
            NODE_BTN_COPY
                | NODE_BTN_EDIT
                | NODE_BTN_XFORM_TRIM
                | NODE_BTN_XFORM_UPPER
                | NODE_BTN_XFORM_LOWER
                | NODE_BTN_XFORM_1LINE
                | NODE_DOC_PREVIEW
                | NODE_INPUT_COMPOSE
                | NODE_BTN_COMPOSE_SAVE
                | NODE_BTN_COMPOSE_SAVE_COPY
        );

    if !arg_is_secret && !targets_selected_secret {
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

fn clamp_utf8(s: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if out.len() + ch.len_utf8() > max_bytes {
            break;
        }
        out.push(ch);
    }
    out
}

fn parse_tab_arg(arg: &str) -> Option<FilterTab> {
    let s = arg.trim();
    if verb_eq(s, "all") || s == "0" {
        Some(FilterTab::All)
    } else if verb_eq(s, "pinned") || verb_eq(s, "pin") || s == "1" {
        Some(FilterTab::Pinned)
    } else if verb_eq(s, "code") || s == "2" {
        Some(FilterTab::Code)
    } else if verb_eq(s, "urls") || verb_eq(s, "url") || verb_eq(s, "links") || s == "3" {
        Some(FilterTab::Urls)
    } else if verb_eq(s, "commands") || verb_eq(s, "cmds") || verb_eq(s, "cmd") || s == "4" {
        Some(FilterTab::Commands)
    } else if verb_eq(s, "text") || verb_eq(s, "plain") || s == "5" {
        Some(FilterTab::Text)
    } else {
        None
    }
}

fn parse_sort_arg(arg: &str) -> Option<SortMode> {
    let s = arg.trim();
    if verb_eq(s, "recent") {
        Some(SortMode::Recent)
    } else if verb_eq(s, "pinned") || verb_eq(s, "pinned_first") || verb_eq(s, "pinnedfirst") {
        Some(SortMode::PinnedFirst)
    } else if verb_eq(s, "used") || verb_eq(s, "most_used") || verb_eq(s, "mostused") {
        Some(SortMode::MostUsed)
    } else {
        None
    }
}

fn parse_transform_arg(arg: &str) -> Option<TransformKind> {
    let s = arg.trim();
    if verb_eq(s, "trim") {
        Some(TransformKind::Trim)
    } else if verb_eq(s, "upper") || verb_eq(s, "uppercase") {
        Some(TransformKind::Upper)
    } else if verb_eq(s, "lower") || verb_eq(s, "lowercase") {
        Some(TransformKind::Lower)
    } else if verb_eq(s, "1line")
        || verb_eq(s, "1-line")
        || verb_eq(s, "singleline")
        || verb_eq(s, "single_line")
    {
        Some(TransformKind::SingleLine)
    } else {
        None
    }
}

fn scroll_list_arg(eng: &mut ClipTrayEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = eng.filtered_ids().len();
    let max_scroll = total.saturating_sub(VISIBLE_ROWS);
    if verb_eq(s, "up") {
        eng.list_scroll = eng.list_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        eng.list_scroll = (eng.list_scroll + 1).min(max_scroll);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        eng.list_scroll = eng.list_scroll.saturating_sub(VISIBLE_ROWS);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        eng.list_scroll = (eng.list_scroll + VISIBLE_ROWS).min(max_scroll);
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        eng.list_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        eng.list_scroll = max_scroll;
    } else if let Some(next) = parse_adjust_delta(s, eng.list_scroll as i32, 1, 0, max_scroll as i32) {
        eng.list_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    eng.set_status(
        format!("History scroll {}/{}", eng.list_scroll, max_scroll),
        StatusTone::Neutral,
    );
    SemanticOutcome::Ok
}

fn scroll_preview_by(eng: &mut ClipTrayEngine, delta: i32) -> SemanticOutcome {
    let Some(item) = eng.selected_item() else {
        return SemanticOutcome::NotFound;
    };
    let total = wrap_lines(&item.text, PREVIEW_MAX_COLS).len();
    if total <= PREVIEW_VISIBLE_LINES {
        return SemanticOutcome::NotFound;
    }
    let max_scroll = total.saturating_sub(PREVIEW_VISIBLE_LINES) as i32;
    let next = (eng.preview_scroll as i32 + delta).clamp(0, max_scroll) as usize;
    eng.preview_scroll = next;
    eng.set_status(
        format!("Preview line {} of {total}", next + 1),
        StatusTone::Neutral,
    );
    SemanticOutcome::Ok
}

fn scroll_preview_arg(eng: &mut ClipTrayEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let Some(item) = eng.selected_item() else {
        return SemanticOutcome::NotFound;
    };
    let total = wrap_lines(&item.text, PREVIEW_MAX_COLS).len();
    let max_scroll = total.saturating_sub(PREVIEW_VISIBLE_LINES);
    if verb_eq(s, "up") {
        eng.preview_scroll = eng.preview_scroll.saturating_sub(3);
    } else if verb_eq(s, "down") {
        eng.preview_scroll = (eng.preview_scroll + 3).min(max_scroll);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        eng.preview_scroll = eng.preview_scroll.saturating_sub(PREVIEW_VISIBLE_LINES);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        eng.preview_scroll = (eng.preview_scroll + PREVIEW_VISIBLE_LINES).min(max_scroll);
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        eng.preview_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        eng.preview_scroll = max_scroll;
    } else if let Some(next) =
        parse_adjust_delta(s, eng.preview_scroll as i32, 3, 0, max_scroll as i32)
    {
        eng.preview_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    eng.set_status(
        format!("Preview line {} of {total}", eng.preview_scroll + 1),
        StatusTone::Neutral,
    );
    SemanticOutcome::Ok
}

fn resolve_target_clip_id(eng: &ClipTrayEngine, args: &str) -> Option<u64> {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return eng.selected_id;
    }
    if let Some(id_str) = parse_kv_arg(trimmed, "id") {
        let id = id_str.parse::<u64>().ok()?;
        return eng.get(id).map(|it| it.id);
    }
    if let Some(slot_str) = parse_kv_arg(trimmed, "slot") {
        let slot = slot_str.parse::<usize>().ok()?;
        let filtered = eng.filtered_ids();
        return filtered.get(eng.list_scroll + slot).copied();
    }
    if let Some(rest) = trimmed.strip_prefix('#') {
        let id = rest.parse::<u64>().ok()?;
        return eng.get(id).map(|it| it.id);
    }
    if let Ok(slot) = trimmed.parse::<usize>() {
        let filtered = eng.filtered_ids();
        if let Some(&id) = filtered.get(eng.list_scroll + slot) {
            return Some(id);
        }
        return eng.get(slot as u64).map(|it| it.id);
    }
    None
}

fn set_search_query_safe(eng: &mut ClipTrayEngine, raw: &str) {
    let q = clamp_utf8(raw.trim_matches(['\r', '\n']), 96);
    eng.compose = None;
    eng.search_focused = true;
    eng.set_query(q.clone(), VISIBLE_ROWS);
    let count = eng.filtered_ids().len();
    if q.is_empty() {
        eng.set_status("Search cleared", StatusTone::Neutral);
    } else if looks_like_secret(&q) {
        eng.set_status(
            format!("Search \"[REDACTED]\" — {count} clip{} matched", plural_s(count)),
            StatusTone::Neutral,
        );
    } else {
        eng.set_status(
            format!("Search \"{q}\" — {count} clip{} matched", plural_s(count)),
            StatusTone::Neutral,
        );
    }
}

/// Execute a Semantic Control v3 command string on `NID_APP_CTL`.
pub fn execute_command(eng: &mut ClipTrayEngine, raw: &str) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if !verb_eq(verb, "clear") {
        eng.confirm_clear = false;
    }

    if verb_eq(verb, "tab") {
        let raw_tab = parse_kv_arg(args, "tab").unwrap_or(args.trim());
        if verb_eq(raw_tab, "next") {
            let next = eng.filter.next();
            eng.search_focused = false;
            eng.set_filter(next, VISIBLE_ROWS);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(raw_tab, "prev") {
            let prev = eng.filter.prev();
            eng.search_focused = false;
            eng.set_filter(prev, VISIBLE_ROWS);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let Some(tab) = parse_tab_arg(raw_tab) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.search_focused = false;
        eng.set_filter(tab, VISIBLE_ROWS);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "sort") {
        let raw_sort = parse_kv_arg(args, "mode").unwrap_or(args.trim());
        if raw_sort.is_empty() || verb_eq(raw_sort, "next") {
            eng.cycle_sort(VISIBLE_ROWS);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let Some(mode) = parse_sort_arg(raw_sort) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.set_sort(mode, VISIBLE_ROWS);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "search") {
        let q = parse_kv_arg(args, "q")
            .or_else(|| parse_kv_arg(args, "query"))
            .unwrap_or(args.trim());
        set_search_query_safe(eng, q);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "search.clear") {
        eng.set_query(String::new(), VISIBLE_ROWS);
        eng.search_focused = false;
        eng.set_status("Search cleared", StatusTone::Neutral);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "select") {
        let a = args.trim();
        if a.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.search_focused = false;
        eng.compose = None;
        if verb_eq(a, "next") {
            eng.move_selection(1, VISIBLE_ROWS);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "prev") {
            eng.move_selection(-1, VISIBLE_ROWS);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "first") || verb_eq(a, "top") {
            eng.move_selection(-10_000, VISIBLE_ROWS);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "last") || verb_eq(a, "bottom") {
            eng.move_selection(10_000, VISIBLE_ROWS);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let Some(id) = resolve_target_clip_id(eng, a) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        eng.select_by_id(id, VISIBLE_ROWS);
        eng.set_status(format!("Selected clip #{id}"), StatusTone::Neutral);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "copy") || verb_eq(verb, "paste") {
        let Some(id) = resolve_target_clip_id(eng, args) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        let Some(item) = eng.get(id).cloned() else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        eng.search_focused = false;
        eng.compose = None;
        eng.select_by_id(id, VISIBLE_ROWS);
        eng.mark_restored(item.id, &item.text, None);
        if looks_like_secret(&item.text) {
            eng.sem_log
                .log_secret(0, LogActor::Agent, NID_APP_CTL, "clip.copy", &format!("clip #{id}"));
        }
        return (
            SemanticOutcome::Ok,
            SemanticEffect::RestoreClipboard {
                id: item.id,
                payload: item.text,
            },
        );
    }

    if verb_eq(verb, "transform") {
        let raw_kind = parse_kv_arg(args, "kind").unwrap_or(args.trim());
        let Some(kind) = parse_transform_arg(raw_kind) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        let Some(item) = eng.selected_item().cloned() else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        let transformed = apply_transform(&item.text, kind);
        if transformed.is_empty() {
            eng.set_status("Transform produced empty text", StatusTone::Warning);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        eng.mark_restored(item.id, &transformed, Some(kind.label()));
        if looks_like_secret(&item.text) || looks_like_secret(&transformed) {
            eng.sem_log.log_secret(
                0,
                LogActor::Agent,
                NID_APP_CTL,
                "clip.transform",
                &format!("clip #{}", item.id),
            );
        }
        return (
            SemanticOutcome::Ok,
            SemanticEffect::RestoreClipboard {
                id: item.id,
                payload: transformed,
            },
        );
    }

    if verb_eq(verb, "pin") {
        let trimmed = args.trim();
        let target_id = if parse_kv_arg(trimmed, "id").is_some()
            || trimmed.starts_with('#')
            || trimmed.parse::<usize>().is_ok()
        {
            resolve_target_clip_id(eng, trimmed)
        } else {
            eng.selected_id
        };
        let Some(id) = target_id else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        let desired: Option<bool> = if verb_eq(trimmed, "on") || verb_eq(trimmed, "true") {
            Some(true)
        } else if verb_eq(trimmed, "off") || verb_eq(trimmed, "false") {
            Some(false)
        } else {
            None
        };
        if let Some(want) = desired {
            let cur = eng.get(id).map(|it| it.pinned).unwrap_or(false);
            if cur != want {
                eng.toggle_pin(id, VISIBLE_ROWS);
            } else {
                eng.set_status(
                    if want {
                        format!("Clip #{id} already pinned")
                    } else {
                        format!("Clip #{id} already unpinned")
                    },
                    StatusTone::Neutral,
                );
            }
        } else {
            eng.toggle_pin(id, VISIBLE_ROWS);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "delete") {
        let Some(id) = resolve_target_clip_id(eng, args) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        if eng.delete_item(id, VISIBLE_ROWS) {
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::NotFound, SemanticEffect::None);
    }

    if verb_eq(verb, "add") {
        let pin = parse_kv_arg(args, "pin")
            .map(|v| v == "1" || verb_eq(v, "true") || verb_eq(v, "yes"))
            .unwrap_or(false);
        let text = if let Some(t) = parse_kv_arg(args, "text") {
            t
        } else if let Some(rest) = args
            .trim()
            .strip_prefix("pin=1 ")
            .or_else(|| args.trim().strip_prefix("pin=true "))
            .or_else(|| args.trim().strip_prefix("pin=0 "))
            .or_else(|| args.trim().strip_prefix("pin=false "))
        {
            rest.trim()
        } else {
            args.trim()
        };
        if text.trim().is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let secret = looks_like_secret(text);
        if let Some(id) = eng.save_composed(text, pin, None) {
            eng.ensure_valid_selection(VISIBLE_ROWS);
            if secret {
                eng.sem_log.log_secret(
                    0,
                    LogActor::Agent,
                    NID_APP_CTL,
                    "clip.add",
                    &format!("clip #{id}"),
                );
            }
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "capture") {
        eng.set_status("Capturing system clipboard...", StatusTone::Neutral);
        return (SemanticOutcome::Ok, SemanticEffect::CaptureClipboard);
    }

    if verb_eq(verb, "poll") {
        let a = args.trim();
        let next = if a.is_empty() || verb_eq(a, "toggle") {
            !eng.poll_enabled
        } else if verb_eq(a, "on") || verb_eq(a, "true") || a == "1" {
            true
        } else if verb_eq(a, "off") || verb_eq(a, "false") || a == "0" {
            false
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.poll_enabled = next;
        eng.dirty = true;
        eng.set_status(
            if eng.poll_enabled {
                "Live clipboard polling resumed"
            } else {
                "Live clipboard polling paused"
            },
            StatusTone::Neutral,
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "clear") {
        let a = args.trim();
        if verb_eq(a, "cancel") {
            eng.confirm_clear = false;
            eng.set_status("Clear cancelled", StatusTone::Neutral);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(a, "confirm") || verb_eq(a, "force") {
            eng.confirm_clear = true;
            eng.press_clear_history(VISIBLE_ROWS);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if a.is_empty() {
            eng.press_clear_history(VISIBLE_ROWS);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "compose.new") {
        eng.open_compose_new();
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "compose.edit") {
        eng.open_compose_edit_selected();
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "compose.set") {
        if eng.compose.is_none() {
            eng.open_compose_new();
        }
        let updated = if let Some(comp) = eng.compose.as_mut() {
            comp.buffer = clamp_utf8(args, 8192);
            Some((comp.buffer.chars().count(), looks_like_secret(&comp.buffer)))
        } else {
            None
        };
        if let Some((chars, secret)) = updated {
            eng.set_status(
                format!("Draft updated ({chars} char{})", plural_s(chars)),
                StatusTone::Neutral,
            );
            if secret {
                eng.sem_log.log_secret(
                    0,
                    LogActor::Agent,
                    NODE_INPUT_COMPOSE,
                    "compose.set",
                    "Snippet Editor",
                );
            }
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::NotFound, SemanticEffect::None);
    }

    if verb_eq(verb, "compose.pin") {
        let Some(comp) = eng.compose.as_mut() else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        let a = args.trim();
        let next = if a.is_empty() || verb_eq(a, "toggle") {
            !comp.pin_on_save
        } else if verb_eq(a, "on") || verb_eq(a, "true") || a == "1" {
            true
        } else if verb_eq(a, "off") || verb_eq(a, "false") || a == "0" {
            false
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        comp.pin_on_save = next;
        eng.set_status(
            if next {
                "Will pin snippet on save"
            } else {
                "Snippet will be saved unpinned"
            },
            StatusTone::Neutral,
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "compose.save") {
        let Some(comp) = eng.compose.clone() else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        let also_copy = verb_eq(args.trim(), "copy");
        if !args.trim().is_empty() && !also_copy {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let Some(id) = eng.save_composed(&comp.buffer, comp.pin_on_save, comp.editing_id) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.ensure_valid_selection(VISIBLE_ROWS);
        if also_copy {
            eng.mark_restored(id, &comp.buffer, None);
            return (
                SemanticOutcome::Ok,
                SemanticEffect::RestoreClipboard {
                    id,
                    payload: comp.buffer,
                },
            );
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "compose.cancel") {
        eng.compose = None;
        eng.set_status("Cancelled snippet composer", StatusTone::Neutral);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "scroll") {
        return (scroll_list_arg(eng, args), SemanticEffect::None);
    }

    if verb_eq(verb, "preview.scroll") {
        return (scroll_preview_arg(eng, args), SemanticEffect::None);
    }

    if verb_eq(verb, "save") {
        eng.dirty = true;
        eng.set_status("Persisting clipboard history...", StatusTone::Neutral);
        return (SemanticOutcome::Ok, SemanticEffect::SaveHistory);
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        eng.set_status(
            format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", ")),
            StatusTone::Neutral,
        );
        eng.sem_log
            .log_state(0, "cmd.help", "cliptray", "listed commands");
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(eng);
        eng.set_status(
            format!(
                "Schema v3: {} commands ({} bytes JSON)",
                COMMANDS.len(),
                json.len()
            ),
            StatusTone::Neutral,
        );
        eng.sem_log.log_state(
            0,
            "cmd.schema",
            "cliptray",
            &format!("{} cmds {}B", COMMANDS.len(), json.len()),
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "status") {
        let filtered = eng.filtered_ids().len();
        let log_tail = eng.sem_log.summary_text();
        let summary = if log_tail.is_empty() {
            format!(
                "{} clips ({} pinned, {} shown) | {} | {} | poll={}",
                eng.items.len(),
                eng.pinned_count(),
                filtered,
                eng.filter.label(),
                eng.sort.label(),
                if eng.poll_enabled { "ON" } else { "OFF" }
            )
        } else {
            format!(
                "{} clips ({} pin, {} shown) | {} | log: {}",
                eng.items.len(),
                eng.pinned_count(),
                filtered,
                eng.filter.label(),
                log_tail
            )
        };
        eng.set_status(summary, StatusTone::Neutral);
        eng.sem_log
            .log_state(0, "cmd.status", "cliptray", "reported status");
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    let safe_verb = if looks_like_secret(raw) {
        "[REDACTED]"
    } else {
        verb
    };
    eng.sem_log
        .log_error(0, NID_APP_CTL, "cmd.unknown", safe_verb, "unknown command");
    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

pub fn handle_semantic_act(
    eng: &mut ClipTrayEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    if node_id != NODE_BTN_CLEAR && node_id != NID_APP_CTL {
        eng.confirm_clear = false;
    }

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(eng, cmd)
            }
            SemanticAction::Invoke | SemanticAction::Select => execute_command(eng, "status"),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                (scroll_list_arg(eng, arg), SemanticEffect::None)
            }
            SemanticAction::Toggle => execute_command(eng, "poll toggle"),
        };
    }

    // Filter tabs
    if let Some(tab) = node_id_to_tab(node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                eng.search_focused = false;
                eng.set_filter(tab, VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Visible list rows
    if (NODE_ROW_BASE..NODE_ROW_BASE + VISIBLE_ROWS as u32).contains(&node_id) {
        let slot = (node_id - NODE_ROW_BASE) as usize;
        let filtered = eng.filtered_ids();
        let start = if filtered.is_empty() {
            0
        } else {
            eng.list_scroll.min(filtered.len().saturating_sub(1))
        };
        let Some(&id) = filtered.get(start + slot) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        return match action {
            SemanticAction::Select | SemanticAction::Focus => {
                eng.search_focused = false;
                eng.compose = None;
                eng.select_by_id(id, VISIBLE_ROWS);
                eng.set_status(format!("Selected clip #{id}"), StatusTone::Neutral);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.compose = None;
                eng.select_by_id(id, VISIBLE_ROWS);
                let Some(item) = eng.get(id).cloned() else {
                    return (SemanticOutcome::NotFound, SemanticEffect::None);
                };
                eng.mark_restored(item.id, &item.text, None);
                (
                    SemanticOutcome::Ok,
                    SemanticEffect::RestoreClipboard {
                        id: item.id,
                        payload: item.text,
                    },
                )
            }
            SemanticAction::Toggle => {
                eng.toggle_pin(id, VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                (scroll_list_arg(eng, arg), SemanticEffect::None)
            }
            SemanticAction::SetValue(_) | SemanticAction::Command(_) => {
                (SemanticOutcome::Unsupported, SemanticEffect::None)
            }
        };
    }

    // Row pin checkboxes
    if (NODE_ROW_PIN_BASE..NODE_ROW_PIN_BASE + VISIBLE_ROWS as u32).contains(&node_id) {
        let slot = (node_id - NODE_ROW_PIN_BASE) as usize;
        let filtered = eng.filtered_ids();
        let start = if filtered.is_empty() {
            0
        } else {
            eng.list_scroll.min(filtered.len().saturating_sub(1))
        };
        let Some(&id) = filtered.get(start + slot) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        return match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                eng.toggle_pin(id, VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => {
                eng.select_by_id(id, VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    match node_id {
        NODE_INPUT_SEARCH => match action {
            SemanticAction::SetValue(text) => {
                set_search_query_safe(eng, text);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.compose = None;
                eng.search_focused = true;
                eng.set_status("Search focused — type to filter clips", StatusTone::Neutral);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SEARCH_CLEAR => {
            if eng.query.is_empty() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.set_query(String::new(), VISIBLE_ROWS);
                    eng.search_focused = true;
                    eng.set_status("Search cleared", StatusTone::Neutral);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_CHK_LIVE_POLL => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                eng.poll_enabled = !eng.poll_enabled;
                eng.dirty = true;
                eng.set_status(
                    if eng.poll_enabled {
                        "Live clipboard polling resumed"
                    } else {
                        "Live clipboard polling paused"
                    },
                    StatusTone::Neutral,
                );
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_CAPTURE => match action {
            SemanticAction::Invoke => {
                eng.set_status("Capturing system clipboard...", StatusTone::Neutral);
                (SemanticOutcome::Ok, SemanticEffect::CaptureClipboard)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_NEW_CLIP => match action {
            SemanticAction::Invoke => {
                if eng.compose.is_some() {
                    eng.compose = None;
                    eng.set_status("Returned to clip inspector", StatusTone::Neutral);
                } else {
                    eng.open_compose_new();
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_CLEAR => match action {
            SemanticAction::Invoke => {
                eng.press_clear_history(VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SORT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.cycle_sort(VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                if let Some(mode) = parse_sort_arg(s) {
                    eng.set_sort(mode, VISIBLE_ROWS);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else if verb_eq(s, "inc") || verb_eq(s, "next") || s == "+1" {
                    eng.cycle_sort(VISIBLE_ROWS);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else if verb_eq(s, "dec") || verb_eq(s, "prev") || s == "-1" {
                    let prev = match eng.sort {
                        SortMode::Recent => SortMode::MostUsed,
                        SortMode::PinnedFirst => SortMode::Recent,
                        SortMode::MostUsed => SortMode::PinnedFirst,
                    };
                    eng.set_sort(prev, VISIBLE_ROWS);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // Inspector-only controls
        NODE_BTN_XFORM_TRIM
        | NODE_BTN_XFORM_UPPER
        | NODE_BTN_XFORM_LOWER
        | NODE_BTN_XFORM_1LINE => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let Some(item) = eng.selected_item().cloned() else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            if !matches!(action, SemanticAction::Invoke) {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            let kind = match node_id {
                NODE_BTN_XFORM_TRIM => TransformKind::Trim,
                NODE_BTN_XFORM_UPPER => TransformKind::Upper,
                NODE_BTN_XFORM_LOWER => TransformKind::Lower,
                _ => TransformKind::SingleLine,
            };
            let transformed = apply_transform(&item.text, kind);
            if transformed.is_empty() {
                eng.set_status("Transform produced empty text", StatusTone::Warning);
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            eng.mark_restored(item.id, &transformed, Some(kind.label()));
            (
                SemanticOutcome::Ok,
                SemanticEffect::RestoreClipboard {
                    id: item.id,
                    payload: transformed,
                },
            )
        }

        NODE_BTN_EDIT => {
            if eng.compose.is_some() || eng.selected_item().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.open_compose_edit_selected();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_COPY => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let Some(item) = eng.selected_item().cloned() else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke => {
                    eng.mark_restored(item.id, &item.text, None);
                    (
                        SemanticOutcome::Ok,
                        SemanticEffect::RestoreClipboard {
                            id: item.id,
                            payload: item.text,
                        },
                    )
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_PIN => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let Some(id) = eng.selected_id else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    eng.toggle_pin(id, VISIBLE_ROWS);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_DELETE => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let Some(id) = eng.selected_id else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke => {
                    eng.delete_item(id, VISIBLE_ROWS);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_PREVIEW_UP => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => (scroll_preview_by(eng, -3), SemanticEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_PREVIEW_DOWN => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => (scroll_preview_by(eng, 3), SemanticEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_DOC_PREVIEW => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let Some(item) = eng.selected_item().cloned() else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            match action {
                SemanticAction::Focus => {
                    eng.search_focused = false;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Invoke => {
                    eng.mark_restored(item.id, &item.text, None);
                    (
                        SemanticOutcome::Ok,
                        SemanticEffect::RestoreClipboard {
                            id: item.id,
                            payload: item.text,
                        },
                    )
                }
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    (scroll_preview_arg(eng, arg), SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // Compose-only controls
        NODE_INPUT_COMPOSE => {
            let Some(comp) = eng.compose.as_mut() else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::SetValue(text) => {
                    comp.buffer = clamp_utf8(text, 8192);
                    let chars = comp.buffer.chars().count();
                    eng.set_status(
                        format!("Draft updated ({chars} char{})", plural_s(chars)),
                        StatusTone::Neutral,
                    );
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_CHK_COMPOSE_PIN => {
            let Some(comp) = eng.compose.as_mut() else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    comp.pin_on_save = !comp.pin_on_save;
                    let pinned = comp.pin_on_save;
                    eng.set_status(
                        if pinned {
                            "Will pin snippet on save"
                        } else {
                            "Snippet will be saved unpinned"
                        },
                        StatusTone::Neutral,
                    );
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_COMPOSE_SAVE_COPY | NODE_BTN_COMPOSE_SAVE => {
            let Some(comp) = eng.compose.clone() else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            if !matches!(action, SemanticAction::Invoke) {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            let also_copy = node_id == NODE_BTN_COMPOSE_SAVE_COPY;
            if let Some(id) = eng.save_composed(&comp.buffer, comp.pin_on_save, comp.editing_id) {
                eng.ensure_valid_selection(VISIBLE_ROWS);
                if also_copy {
                    eng.mark_restored(id, &comp.buffer, None);
                    return (
                        SemanticOutcome::Ok,
                        SemanticEffect::RestoreClipboard {
                            id,
                            payload: comp.buffer,
                        },
                    );
                }
            }
            (SemanticOutcome::Ok, SemanticEffect::None)
        }

        NODE_BTN_COMPOSE_CANCEL => {
            if eng.compose.is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.compose = None;
                    eng.set_status("Cancelled snippet composer", StatusTone::Neutral);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_LIST_CLIPS => match action {
            SemanticAction::Focus => {
                eng.search_focused = false;
                eng.compose = None;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                (scroll_list_arg(eng, arg), SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{WIN_H, WIN_W};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role,
        SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_SECRET, ST_SELECTED,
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
    fn semantic_tree_valid_v3_across_default_search_empty_scroll_and_compose_states() {
        let mut eng = ClipTrayEngine::new_with_samples();

        // 1. Default inspector view
        let t_default = build_semantic_tree(&eng);
        t_default.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_default.find(NID_APP_CTL).unwrap().label, "ClipTray Control");
        assert_eq!(t_default.find(NODE_LIST_CLIPS).unwrap().role, Role::ScrollArea);
        assert_eq!(t_default.find(NODE_ROW_BASE).unwrap().parent_id, NODE_LIST_CLIPS);
        assert_eq!(t_default.find(NODE_ROW_PIN_BASE).unwrap().parent_id, NODE_LIST_CLIPS);
        assert!(t_default.find(NODE_INPUT_SEARCH).is_some());
        assert!(t_default.find(NODE_BTN_COPY).is_some());
        assert!(t_default.find(NODE_DOC_PREVIEW).is_some());
        assert!(t_default.find(NODE_STATUS).is_some());
        assert!(t_default
            .find(NODE_DOC_PREVIEW)
            .unwrap()
            .value
            .contains("clamp_i32"));

        // 2. Active search query with Clear Search button
        eng.set_query(String::from("cargo"), VISIBLE_ROWS);
        eng.search_focused = true;
        let t_search = build_semantic_tree(&eng);
        t_search.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_search.find(NODE_BTN_SEARCH_CLEAR).is_some());
        assert_ne!(t_search.find(NODE_INPUT_SEARCH).unwrap().states & ST_FOCUSED, 0);
        assert_eq!(t_search.find(NODE_INPUT_SEARCH).unwrap().value, "cargo");

        // 3. No matching results (empty state)
        eng.set_query(String::from("zzz_no_match_zzz"), VISIBLE_ROWS);
        let t_empty = build_semantic_tree(&eng);
        t_empty.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_empty.find(NODE_ROW_BASE).is_none());
        assert!(t_empty.find(NODE_BTN_COPY).is_none());
        assert_eq!(t_empty.find(NODE_DOC_PREVIEW).unwrap().value, "No clip selected");

        // 4. Long scrollable clip preview
        eng.set_query(String::new(), VISIBLE_ROWS);
        let long_text = (1..=20)
            .map(|i| format!("Line {i:02}: clipboard content entry"))
            .collect::<Vec<_>>()
            .join("\n");
        let long_id = eng.save_composed(&long_text, false, None).unwrap();
        eng.select_by_id(long_id, VISIBLE_ROWS);
        let t_scroll = build_semantic_tree(&eng);
        t_scroll.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_scroll.find(NODE_BTN_PREVIEW_UP).is_some());
        assert!(t_scroll.find(NODE_BTN_PREVIEW_DOWN).is_some());

        // 5. Compose New & Edit states
        eng.open_compose_new();
        let t_compose = build_semantic_tree(&eng);
        t_compose.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_compose.find(NODE_INPUT_COMPOSE).is_some());
        assert!(t_compose.find(NODE_BTN_COMPOSE_SAVE_COPY).is_some());
        assert!(t_compose.find(NODE_BTN_COPY).is_none());

        eng.compose = None;
        eng.open_compose_edit_selected();
        let t_edit = build_semantic_tree(&eng);
        t_edit.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_edit
            .find(NODE_READOUT_DETAIL_HEADER)
            .unwrap()
            .label
            .starts_with("Edit Clip #"));
    }

    #[test]
    fn semantic_tree_never_leaks_secret_clips_or_compose_secrets() {
        let mut eng = ClipTrayEngine::new_empty();
        let secret_val = "sk-live-SuperSecretToken987654321";
        let id = eng.capture_clipboard(secret_val).unwrap();
        eng.select_by_id(id, VISIBLE_ROWS);

        let tree = build_semantic_tree(&eng);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);

        // Both list row and preview MUST carry ST_SECRET and empty value!
        let row = tree.find(NODE_ROW_BASE).unwrap();
        assert_ne!(row.states & ST_SECRET, 0);
        assert!(row.value.is_empty());
        assert!(row.label.contains("[secret redacted]"));

        let preview = tree.find(NODE_DOC_PREVIEW).unwrap();
        assert_eq!(preview.role, Role::Password);
        assert_ne!(preview.states & ST_SECRET, 0);
        assert!(preview.value.is_empty());

        for node in tree.nodes() {
            assert!(
                !node.label.contains("SuperSecretToken") && !node.value.contains("SuperSecretToken"),
                "secret leaked in node {} ('{}' = '{}')",
                node.id,
                node.label,
                node.value
            );
        }

        // Also redact while editing a secret in Compose mode
        eng.open_compose_edit_selected();
        let t_comp = build_semantic_tree(&eng);
        t_comp.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let editor = t_comp.find(NODE_INPUT_COMPOSE).unwrap();
        assert_eq!(editor.role, Role::Password);
        assert_ne!(editor.states & ST_SECRET, 0);
        assert!(editor.value.is_empty());
    }

    #[test]
    fn semantic_act_handles_all_8_variants_and_controls() {
        let mut eng = ClipTrayEngine::new_with_samples();

        // Unknown node ID returns NotFound
        let (out, eff) = handle_semantic_act(&mut eng, 999_999, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::NotFound);
        assert_eq!(eff, SemanticEffect::None);

        // Select a filter tab
        let (out, _) = handle_semantic_act(&mut eng, NODE_TAB_URLS, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.filter, FilterTab::Urls);
        let t_urls = build_semantic_tree(&eng);
        assert_ne!(t_urls.find(NODE_TAB_URLS).unwrap().states & ST_SELECTED, 0);

        // Switch back to All
        let (out, _) = handle_semantic_act(&mut eng, NODE_TAB_ALL, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.filter, FilterTab::All);

        // Scroll history list via Scroll & Adjust on NODE_LIST_CLIPS
        let (out, _) =
            handle_semantic_act(&mut eng, NODE_LIST_CLIPS, SemanticAction::Scroll("down"));
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.list_scroll, 1);
        let (out, _) =
            handle_semantic_act(&mut eng, NODE_LIST_CLIPS, SemanticAction::Adjust("top"));
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.list_scroll, 0);

        // Adjust on Sort button
        let sort_before = eng.sort;
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_SORT, SemanticAction::Adjust("inc"));
        assert_eq!(out, SemanticOutcome::Ok);
        assert_ne!(eng.sort, sort_before);
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_SORT, SemanticAction::Adjust("dec"));
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.sort, sort_before);

        // SetValue on search textbox filters live
        let (out, _) = handle_semantic_act(
            &mut eng,
            NODE_INPUT_SEARCH,
            SemanticAction::SetValue("cargo"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.query, "cargo");
        assert!(eng.search_focused);
        assert!(!eng.filtered_ids().is_empty());

        // Invoke Clear Search button
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_SEARCH_CLEAR, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.query.is_empty());
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_SEARCH_CLEAR, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::NotFound);

        // Toggle Live Poll checkbox
        let poll_before = eng.poll_enabled;
        let (out, _) = handle_semantic_act(&mut eng, NODE_CHK_LIVE_POLL, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.poll_enabled, !poll_before);
        let t_poll = build_semantic_tree(&eng);
        let checked = (t_poll.find(NODE_CHK_LIVE_POLL).unwrap().states & ST_CHECKED) != 0;
        assert_eq!(checked, eng.poll_enabled);

        // Select row #2 and invoke Copy + UPPER transform
        let second_id = eng.filtered_ids()[1];
        let (out, _) = handle_semantic_act(&mut eng, NODE_ROW_BASE + 1, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.selected_id, Some(second_id));

        let (out, eff) = handle_semantic_act(&mut eng, NODE_BTN_COPY, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(matches!(eff, SemanticEffect::RestoreClipboard { id, .. } if id == second_id));

        let (out, eff) = handle_semantic_act(&mut eng, NODE_BTN_XFORM_UPPER, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        match eff {
            SemanticEffect::RestoreClipboard { payload, .. } => {
                assert_eq!(payload, eng.get(second_id).unwrap().text.to_uppercase());
            }
            other => panic!("expected RestoreClipboard, got {other:?}"),
        }

        // Toggle pin via row pin checkbox
        let was_pinned = eng.get(second_id).unwrap().pinned;
        let (out, _) = handle_semantic_act(&mut eng, NODE_ROW_PIN_BASE + 1, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.get(second_id).unwrap().pinned, !was_pinned);

        // Compose workflow via semantic actions
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_NEW_CLIP, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.compose.is_some());

        let (out, _) = handle_semantic_act(
            &mut eng,
            NODE_INPUT_COMPOSE,
            SemanticAction::SetValue("semantic test snippet"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(&mut eng, NODE_CHK_COMPOSE_PIN, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, eff) =
            handle_semantic_act(&mut eng, NODE_BTN_COMPOSE_SAVE_COPY, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.compose.is_none());
        match eff {
            SemanticEffect::RestoreClipboard { id, payload } => {
                assert_eq!(payload, "semantic test snippet");
                assert!(eng.get(id).unwrap().pinned);
            }
            other => panic!("expected RestoreClipboard from compose save, got {other:?}"),
        }

        // Scroll long preview via Scroll on NODE_DOC_PREVIEW
        let long_text = (1..=20)
            .map(|i| format!("Line {i:02}: preview scroll test"))
            .collect::<Vec<_>>()
            .join("\n");
        let long_id = eng.save_composed(&long_text, false, None).unwrap();
        eng.select_by_id(long_id, VISIBLE_ROWS);
        let (out, _) =
            handle_semantic_act(&mut eng, NODE_DOC_PREVIEW, SemanticAction::Scroll("down"));
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.preview_scroll > 0);
        let (out, _) =
            handle_semantic_act(&mut eng, NODE_DOC_PREVIEW, SemanticAction::Scroll("top"));
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.preview_scroll, 0);

        // Focus search box
        let (out, _) = handle_semantic_act(&mut eng, NODE_INPUT_SEARCH, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.search_focused);

        // Capture clipboard emits CaptureClipboard effect
        let (out, eff) = handle_semantic_act(&mut eng, NODE_BTN_CAPTURE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::CaptureClipboard);

        // Two-step clear, Unsupported check, Delete
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_CLEAR, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.confirm_clear);
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_CLEAR, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(!eng.confirm_clear);
        assert!(eng.items.iter().all(|it| it.pinned));

        let (out, _) = handle_semantic_act(
            &mut eng,
            NODE_BTN_COPY,
            SemanticAction::SetValue("unsupported"),
        );
        assert_eq!(out, SemanticOutcome::Unsupported);

        let count_before = eng.items.len();
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_DELETE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.items.len(), count_before - 1);
    }

    #[test]
    fn nid_app_ctl_commands_and_set_value_fallback_cover_all_features() {
        let mut eng = ClipTrayEngine::new_with_samples();

        // Tab & sort commands
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("tab code")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.filter, FilterTab::Code);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::SetValue("tab all")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.filter, FilterTab::All);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("sort recent")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.sort, SortMode::Recent);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("sort used")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.sort, SortMode::MostUsed);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("sort pinned")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.sort, SortMode::PinnedFirst);

        // Search & search.clear
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("search cargo")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.query, "cargo");
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("search.clear")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.query.is_empty());

        // Select, copy, paste, transform, pin, add
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("select next")).0,
            SemanticOutcome::Ok
        );
        let (out, eff) =
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("copy"));
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(matches!(eff, SemanticEffect::RestoreClipboard { .. }));
        let (out, eff) =
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("paste 0"));
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(matches!(eff, SemanticEffect::RestoreClipboard { .. }));
        let (out, eff) = handle_semantic_act(
            &mut eng,
            NID_APP_CTL,
            SemanticAction::Command("transform 1line"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(matches!(eff, SemanticEffect::RestoreClipboard { .. }));

        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("add pin=1 Hello Semantic v3")
            )
            .0,
            SemanticOutcome::Ok
        );
        let added_id = eng.selected_id.unwrap();
        assert!(eng.get(added_id).unwrap().pinned);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("pin off")).0,
            SemanticOutcome::Ok
        );
        assert!(!eng.get(added_id).unwrap().pinned);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("pin on")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.get(added_id).unwrap().pinned);

        // Compose commands
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("compose.new")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.compose.is_some());
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("compose.set line1")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("compose.pin on")).0,
            SemanticOutcome::Ok
        );
        let (out, eff) = handle_semantic_act(
            &mut eng,
            NID_APP_CTL,
            SemanticAction::Command("compose.save copy"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(matches!(
            eff,
            SemanticEffect::RestoreClipboard { ref payload, .. } if payload == "line1"
        ));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("compose.edit")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("compose.cancel")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.compose.is_none());

        // Capture, poll, scroll, preview.scroll, save, help, schema, status
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("capture")),
            (SemanticOutcome::Ok, SemanticEffect::CaptureClipboard)
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("poll off")).0,
            SemanticOutcome::Ok
        );
        assert!(!eng.poll_enabled);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("poll on")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.poll_enabled);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("scroll down")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("scroll top")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("save")),
            (SemanticOutcome::Ok, SemanticEffect::SaveHistory)
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("help")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("tab"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("schema")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("status")).0,
            SemanticOutcome::Ok
        );

        // Clear cancel & confirm, delete
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("clear")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.confirm_clear);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("clear cancel")).0,
            SemanticOutcome::Ok
        );
        assert!(!eng.confirm_clear);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("clear confirm")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.items.iter().all(|it| it.pinned));

        let cnt = eng.items.len();
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("delete")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.items.len(), cnt - 1);

        // Malformed commands return Unsupported cleanly
        for bad in ["", "bogus_cmd", "tab nope", "sort bogus", "transform bogus", "poll maybe"] {
            assert_eq!(
                handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command(bad)).0,
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&eng).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_bounded_and_secret_redacted_in_dispatch() {
        let mut eng = ClipTrayEngine::new_with_samples();
        let tree = build_semantic_tree_for_dispatch(&eng, NID_APP_CTL, "add Safe Note");

        // SetValue on NID_APP_CTL maps to Command and logs as LogKind::Cmd
        let mut logger = core::mem::replace(
            &mut eng.sem_log,
            app_semantic::SemanticLogger::new("cliptray"),
        );
        let out = dispatch_action_logged(
            NID_APP_CTL,
            10,
            Some(SemanticAction::SetValue("add Safe Note")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut eng, nid, act).0,
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "ClipTray Control");

        // Adding a credential via NID_APP_CTL MUST redact the secret from logs & semantic tree!
        let secret_cmd = "add Bearer sk-live-SecretVaultToken99999";
        let sec_tree = build_semantic_tree_for_dispatch(&eng, NID_APP_CTL, secret_cmd);
        let out2 = dispatch_action_logged(
            NID_APP_CTL,
            11,
            Some(SemanticAction::Command(secret_cmd)),
            &mut logger,
            1200,
            Some(&sec_tree),
            |nid, act| handle_semantic_act(&mut eng, nid, act).0,
        );
        assert_eq!(out2, SemanticOutcome::Ok);
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");
        for e in logger.entries() {
            assert!(!e.detail.contains("SecretVaultToken99999"));
            assert!(!e.target.contains("SecretVaultToken99999"));
        }

        // Verify strict ring bound (<= 64), 500ms coalescing, and zero secret leaks.
        assert_logger_bounded_and_redacted(&mut logger);
        eng.sem_log = logger;
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let eng = ClipTrayEngine::new_with_samples();
        let json = schema_json(&eng);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"cliptray\""));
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
            "checked-in semantic.schema.json must match schema_json(&default_engine)"
        );
    }
}
