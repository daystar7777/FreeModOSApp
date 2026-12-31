//! OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command dispatcher,
//! declarative schema generator, and `OP_SEMANTIC_ACT` router for API Client.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Uses the exact window-local `Rect`s painted by `ui.rs` so screen-coordinate translation
//! and direct semantic actions stay 100% synchronized.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{
    contains_secret_pattern, format_schema_json, parse_adjust_delta, parse_command_line,
    parse_kv_arg, redact_detail, verb_eq, CommandSpec, LogActor, Role, SemanticAction,
    SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE,
    CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SECRET, ST_SELECTED,
    ST_VISIBLE,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    build_curl_command, execute_mock_request, format_size, is_sensitive_header_key, is_valid_json,
    redact_sensitive_text, resolve_template, short_url_subtitle, AppState, AuthKind, Environment,
    FocusField, HttpMethod, RequestTab, ResponseTab, SidebarFilter,
};
use crate::layout;

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 is reserved)
// ============================================================================

// Sidebar Filter Tabs & Request/Response Tabs (10..29)
pub const NID_FILTER_ALL: u32 = 10;
pub const NID_FILTER_SAVED: u32 = 11;
pub const NID_FILTER_HIST: u32 = 12;

pub const NID_REQ_TAB_PARAMS: u32 = 15;
pub const NID_REQ_TAB_HEADERS: u32 = 16;
pub const NID_REQ_TAB_BODY: u32 = 17;
pub const NID_REQ_TAB_AUTH: u32 = 18;
pub const NID_REQ_TAB_CURL: u32 = 19;

pub const NID_RESP_TAB_PRETTY: u32 = 22;
pub const NID_RESP_TAB_RAW: u32 = 23;
pub const NID_RESP_TAB_HEADERS: u32 = 24;
pub const NID_RESP_TAB_WIRE: u32 = 25;

// Toolbar & Action Buttons (30..59)
pub const NID_BTN_NEW: u32 = 30;
pub const NID_BTN_DUP: u32 = 31;
pub const NID_BTN_DEL: u32 = 32;
pub const NID_BTN_SAVE: u32 = 33;

pub const NID_BTN_METHOD: u32 = 35;
pub const NID_BTN_SEND: u32 = 36;
pub const NID_BTN_ENV: u32 = 37;

pub const NID_BTN_KV_ADD: u32 = 40;
pub const NID_BTN_BODY_FORMAT: u32 = 41;
pub const NID_BTN_BODY_MINIFY: u32 = 42;
pub const NID_BTN_BODY_CLEAR: u32 = 43;
pub const NID_BTN_CURL_COPY: u32 = 44;

pub const NID_AUTH_NONE: u32 = 45;
pub const NID_AUTH_BEARER: u32 = 46;
pub const NID_AUTH_BASIC: u32 = 47;
pub const NID_AUTH_APIKEY: u32 = 48;

pub const NID_BTN_RESP_COPY: u32 = 50;
pub const NID_BTN_RESP_SCROLL_UP: u32 = 51;
pub const NID_BTN_RESP_SCROLL_DN: u32 = 52;

// Textboxes, Password Inputs & Documents (60..79)
pub const NID_INPUT_URL: u32 = 60;
pub const NID_DOC_BODY: u32 = 61;
pub const NID_INPUT_AUTH1: u32 = 62;
pub const NID_INPUT_AUTH2: u32 = 63;
pub const NID_DOC_CURL: u32 = 64;
pub const NID_DOC_RESPONSE: u32 = 65;

// Visible Sidebar Collection / History Items (80..87, up to 8 visible rows)
pub const NID_SIDEBAR_ITEM_BASE: u32 = 80;
// ScrollArea Containers (88..89)
pub const NID_SIDEBAR_LIST: u32 = 88;
pub const NID_KV_LIST: u32 = 89;

// Visible KV Table Row Controls (90..109: 5 rows x 4 controls each)
// Row i: BASE + i*4 + {0: checkbox, 1: key, 2: value/secret, 3: delete}
pub const NID_KV_ROW_BASE: u32 = 90;

// Readouts, Metrics, Headings & Status (120..129)
pub const NID_HEADING_COLLECTIONS: u32 = 120;
pub const NID_RESP_STATUS: u32 = 121;
pub const NID_RESP_TIME: u32 = 122;
pub const NID_RESP_SIZE: u32 = 123;
pub const NID_RESP_SOURCE: u32 = 124;
pub const NID_BODY_VALIDITY: u32 = 125;
pub const NID_AUTH_PREVIEW: u32 = 126;
pub const NID_STATUS_BAR: u32 = 128;

/// Declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "request.new",
        args: "[name]",
        summary: "Create a new HTTP request",
    },
    CommandSpec {
        verb: "request.select",
        args: "<idx|name>",
        summary: "Select collection request by index or name",
    },
    CommandSpec {
        verb: "request.duplicate",
        args: "",
        summary: "Duplicate active request",
    },
    CommandSpec {
        verb: "request.delete",
        args: "",
        summary: "Delete active request",
    },
    CommandSpec {
        verb: "request.rename",
        args: "<NAME>",
        summary: "Rename active request",
    },
    CommandSpec {
        verb: "request.save",
        args: "",
        summary: "Save request collection to disk",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|saved|history>",
        summary: "Switch sidebar collection filter",
    },
    CommandSpec {
        verb: "history.select",
        args: "<idx>",
        summary: "Inspect recorded response history entry",
    },
    CommandSpec {
        verb: "method",
        args: "<GET|POST|PUT|PATCH|DELETE|HEAD|next>",
        summary: "Set or cycle HTTP method",
    },
    CommandSpec {
        verb: "url",
        args: "<URL>",
        summary: "Set request URL and sync query params",
    },
    CommandSpec {
        verb: "env",
        args: "<live|local|mock|next>",
        summary: "Switch active environment preset",
    },
    CommandSpec {
        verb: "send",
        args: "",
        summary: "Execute active HTTP or Mock request",
    },
    CommandSpec {
        verb: "tab",
        args: "<params|headers|body|auth|curl>",
        summary: "Switch request editor tab",
    },
    CommandSpec {
        verb: "resp.tab",
        args: "<pretty|raw|headers|wire>",
        summary: "Switch response inspector tab",
    },
    CommandSpec {
        verb: "param.add",
        args: "key=<K> val=<V>",
        summary: "Add or update URL query parameter",
    },
    CommandSpec {
        verb: "param.toggle",
        args: "<idx>",
        summary: "Toggle query parameter enabled state",
    },
    CommandSpec {
        verb: "param.delete",
        args: "<idx|key>",
        summary: "Remove query parameter",
    },
    CommandSpec {
        verb: "header.add",
        args: "key=<K> val=<V>",
        summary: "Add or update HTTP request header",
    },
    CommandSpec {
        verb: "header.toggle",
        args: "<idx>",
        summary: "Toggle HTTP request header enabled state",
    },
    CommandSpec {
        verb: "header.delete",
        args: "<idx|key>",
        summary: "Remove HTTP request header",
    },
    CommandSpec {
        verb: "body.set",
        args: "<JSON|TEXT>",
        summary: "Set request body payload",
    },
    CommandSpec {
        verb: "body.format",
        args: "",
        summary: "Pretty-print JSON request body",
    },
    CommandSpec {
        verb: "body.minify",
        args: "",
        summary: "Minify JSON request body",
    },
    CommandSpec {
        verb: "body.clear",
        args: "",
        summary: "Clear request body",
    },
    CommandSpec {
        verb: "auth.mode",
        args: "<none|bearer|basic|apikey>",
        summary: "Select request authentication mode",
    },
    CommandSpec {
        verb: "auth.set",
        args: "primary=<V> [secondary=<V>]",
        summary: "Set authentication credentials (redacted)",
    },
    CommandSpec {
        verb: "copy.curl",
        args: "",
        summary: "Copy generated cURL command to clipboard",
    },
    CommandSpec {
        verb: "copy.response",
        args: "",
        summary: "Copy active response view to clipboard",
    },
    CommandSpec {
        verb: "scroll",
        args: "<sidebar|kv|body|response> <up|down|top|bottom|+N|-N>",
        summary: "Scroll sidebar, KV table, body, or response",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh active request/response status summary",
    },
];

/// OS-level side effect requested by a handled semantic action (executed by `main.rs` on bare-metal).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticSideEffect {
    None,
    SendRequest,
    SaveCollection,
    CopyCurl,
    CopyResponse,
}

/// Compact multi-line text into a single space-normalized preview string so semantic
/// readouts pack maximum structured information into `VALUE_MAX` (96 bytes).
fn compact_preview(s: &str) -> String {
    let mut out = String::new();
    let mut prev_ws = true;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
        if out.len() >= 112 {
            break;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Extra redaction pass for JSON/text response previews so echoed credentials never leak.
fn redact_preview_secrets(text: &str) -> String {
    let first = redact_sensitive_text(text);
    let mut out = Vec::new();
    for line in first.lines() {
        if contains_secret_pattern(line) {
            if let Some(colon) = line.find(':') {
                let prefix = &line[..=colon];
                out.push(format!("{prefix} \"[REDACTED]\""));
            } else {
                out.push(String::from("[REDACTED]"));
            }
        } else {
            out.push(String::from(line));
        }
    }
    out.join("\n")
}

/// Detect whether a semantic command or payload carries secrets (auth tokens, passwords,
/// API keys, or sensitive HTTP headers) so `SemanticLogger` automatically redacts it.
pub fn is_sensitive_command_text(raw: &str) -> bool {
    if contains_secret_pattern(raw) {
        return true;
    }
    let (verb, args) = parse_command_line(raw);
    if verb_eq(verb, "auth.set")
        || verb_eq(verb, "auth.bearer")
        || verb_eq(verb, "auth.basic")
        || verb_eq(verb, "auth.apikey")
        || verb_eq(verb, "auth.token")
        || verb_eq(verb, "auth.password")
    {
        return true;
    }
    if verb_eq(verb, "header.add") || verb_eq(verb, "header.set") {
        let key = parse_kv_arg(args, "key")
            .or_else(|| {
                let (k, _) = parse_command_line(args);
                (!k.is_empty()).then_some(k)
            })
            .unwrap_or("");
        if is_sensitive_header_key(key) {
            return true;
        }
    }
    false
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for API Client.
pub fn schema_json(state: &AppState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("apiclient", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the complete, deterministic OS-native Semantic Control v3 tree for the current app state.
pub fn build_semantic_tree(state: &AppState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let req = state.current();
    let resp = state.active_response();

    // --- 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`) ---
    let resp_brief = if resp.status > 0 {
        format!("{}", resp.status)
    } else {
        resp.reason.clone()
    };
    let ctl_summary = format!(
        "{} {} | {} | {} | {} reqs",
        req.method.as_str(),
        req.name,
        state.env.label(),
        resp_brief,
        state.requests.len()
    );
    tree.app_control(layout::APP_CTL_RECT, "API Client Control", &ctl_summary);

    // --- Sidebar Header & Actions ---
    tree.heading(NID_HEADING_COLLECTIONS, layout::SIDEBAR_HDR_RECT, "Collections");
    tree.button(NID_BTN_NEW, layout::NEW_BTN_RECT, "New Request", true, false);

    // Sidebar Filter Tabs
    let all_lbl = format!("All Requests ({})", state.requests.len());
    let hist_lbl = format!("History ({})", state.history.len());
    tree.tab(
        NID_FILTER_ALL,
        layout::FILTER_ALL_RECT,
        &all_lbl,
        state.sidebar_filter == SidebarFilter::All,
        false,
    );
    tree.tab(
        NID_FILTER_SAVED,
        layout::FILTER_SAVED_RECT,
        "Saved Requests",
        state.sidebar_filter == SidebarFilter::Saved,
        false,
    );
    tree.tab(
        NID_FILTER_HIST,
        layout::FILTER_HIST_RECT,
        &hist_lbl,
        state.sidebar_filter == SidebarFilter::History,
        false,
    );

    // Sidebar ScrollArea Container + Visible Rows (linked via parent_id = NID_SIDEBAR_LIST)
    let indices = state.visible_sidebar_indices();
    let sb_total = indices.len();
    let sb_vis = sb_total
        .saturating_sub(state.sidebar_scroll)
        .min(layout::SIDEBAR_VISIBLE_ROWS);
    let sb_list_lbl = if state.sidebar_filter == SidebarFilter::History {
        "History List"
    } else {
        "Collections List"
    };
    let sb_list_val = if sb_total == 0 {
        String::from("0 items")
    } else {
        format!(
            "{}-{}/{}",
            state.sidebar_scroll + 1,
            state.sidebar_scroll + sb_vis,
            sb_total
        )
    };
    tree.scrollarea(
        NID_SIDEBAR_LIST,
        layout::SIDEBAR_LIST_RECT,
        sb_list_lbl,
        &sb_list_val,
    );

    let mut seen_sidebar_labels: Vec<String> = Vec::new();
    for vis_i in 0..layout::SIDEBAR_VISIBLE_ROWS {
        let abs = state.sidebar_scroll + vis_i;
        let Some(&idx) = indices.get(abs) else {
            break;
        };
        let row_rect = layout::sidebar_row_rect(vis_i);
        let nid = NID_SIDEBAR_ITEM_BASE + (vis_i as u32);
        if state.sidebar_filter == SidebarFilter::History {
            if let Some(h) = state.history.get(idx) {
                let lbl = format!("#{} [{}] {}", idx + 1, h.method.as_str(), h.name);
                let val = if h.status > 0 {
                    format!(
                        "{} ({} ms) {}",
                        h.status,
                        h.elapsed_ms,
                        short_url_subtitle(&h.resolved_url)
                    )
                } else {
                    format!(
                        "ERR ({} ms) {}",
                        h.elapsed_ms,
                        short_url_subtitle(&h.resolved_url)
                    )
                };
                tree.list_item_in(
                    nid,
                    NID_SIDEBAR_LIST,
                    row_rect,
                    &lbl,
                    &val,
                    state.selected_history == Some(idx),
                );
            }
        } else if let Some(r) = state.requests.get(idx) {
            let base_lbl = format!("[{}] {}", r.method.as_str(), r.name);
            let lbl = if seen_sidebar_labels.contains(&base_lbl) {
                format!("{base_lbl} (#{})", abs + 1)
            } else {
                base_lbl
            };
            seen_sidebar_labels.push(lbl.clone());
            let sub = short_url_subtitle(&resolve_template(&r.url, state.env));
            tree.list_item_in(
                nid,
                NID_SIDEBAR_LIST,
                row_rect,
                &lbl,
                &sub,
                state.selected == idx,
            );
        }
    }

    // Sidebar Bottom CRUD Buttons
    tree.button(NID_BTN_DUP, layout::SIDEBAR_DUP_RECT, "Duplicate Request", true, false);
    tree.button(
        NID_BTN_DEL,
        layout::SIDEBAR_DEL_RECT,
        "Delete Request",
        state.requests.len() > 1,
        false,
    );
    tree.button(
        NID_BTN_SAVE,
        layout::SIDEBAR_SAVE_RECT,
        "Save Collection",
        true,
        state.dirty,
    );

    // --- Top Request URL Bar ---
    let method_lbl = format!("Method: {}", req.method.as_str());
    tree.push(
        NID_BTN_METHOD,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE | CAP_SET_VALUE | CAP_ADJUST,
        layout::METHOD_BTN_RECT,
        &method_lbl,
        req.method.as_str(),
    );
    tree.textbox(
        NID_INPUT_URL,
        layout::URL_INPUT_RECT,
        "Request URL",
        &req.url,
        state.focus == FocusField::Url,
    );
    let send_lbl = if state.sending {
        "Sending Request"
    } else {
        "Send Request"
    };
    tree.button(
        NID_BTN_SEND,
        layout::SEND_BTN_RECT,
        send_lbl,
        !state.sending,
        false,
    );

    // --- Request Tabs + Environment Switcher ---
    let enabled_params = state
        .params_cache
        .iter()
        .filter(|p| p.enabled && !p.key.is_empty())
        .count();
    let enabled_hdrs = req
        .headers
        .iter()
        .filter(|h| h.enabled && !h.key.is_empty())
        .count();
    let params_lbl = format!("Params ({enabled_params})");
    let hdrs_lbl = format!("Headers ({enabled_hdrs})");

    let req_tabs = [
        (NID_REQ_TAB_PARAMS, layout::REQ_TAB_RECTS[0], params_lbl.as_str(), RequestTab::Params),
        (NID_REQ_TAB_HEADERS, layout::REQ_TAB_RECTS[1], hdrs_lbl.as_str(), RequestTab::Headers),
        (NID_REQ_TAB_BODY, layout::REQ_TAB_RECTS[2], "Body", RequestTab::Body),
        (NID_REQ_TAB_AUTH, layout::REQ_TAB_RECTS[3], "Auth", RequestTab::Auth),
        (NID_REQ_TAB_CURL, layout::REQ_TAB_RECTS[4], "cURL", RequestTab::Curl),
    ];
    for (nid, rect, lbl, tab) in req_tabs {
        tree.tab(nid, rect, lbl, state.req_tab == tab, false);
    }

    tree.push(
        NID_BTN_ENV,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE | CAP_SET_VALUE | CAP_ADJUST,
        layout::ENV_BTN_RECT,
        state.env.label(),
        state.env.name(),
    );

    // --- Active Request Pane Controls ---
    match state.req_tab {
        RequestTab::Params | RequestTab::Headers => {
            let is_params = state.req_tab == RequestTab::Params;
            let add_lbl = if is_params {
                "Add Query Parameter"
            } else {
                "Add Header"
            };
            tree.button(NID_BTN_KV_ADD, layout::KV_ADD_BTN_RECT, add_lbl, true, false);

            let rows = state.kv_rows();
            let kv_total = rows.len();
            let kv_vis = kv_total
                .saturating_sub(state.kv_scroll)
                .min(layout::KV_VISIBLE_ROWS);
            let kv_list_lbl = if is_params {
                "Query Parameters List"
            } else {
                "Request Headers List"
            };
            let kv_list_val = if kv_total == 0 {
                String::from("0 rows")
            } else {
                format!(
                    "{}-{}/{}",
                    state.kv_scroll + 1,
                    state.kv_scroll + kv_vis,
                    kv_total
                )
            };
            tree.scrollarea(NID_KV_LIST, layout::REQ_INNER_RECT, kv_list_lbl, &kv_list_val);

            let kind = if is_params { "Param" } else { "Header" };
            for vis_i in 0..layout::KV_VISIBLE_ROWS {
                let abs = state.kv_scroll + vis_i;
                let Some(row) = rows.get(abs) else {
                    break;
                };
                let top = layout::kv_row_top(vis_i);
                let row_h = layout::KV_ROW_H - 2;
                let base_id = NID_KV_ROW_BASE + (vis_i as u32) * 4;
                let n = abs + 1;
                let key_tag = if row.key.is_empty() {
                    "(empty)"
                } else {
                    row.key.as_str()
                };

                let chk_r = Rect::from_xywh(layout::KV_TOGGLE_X0, top + 2, 18, 18);
                let key_r = Rect::from_xywh(layout::KV_KEY_X0, top, layout::KV_KEY_W, row_h);
                let val_r = Rect::from_xywh(layout::KV_VAL_X0, top, layout::KV_VAL_W, row_h);
                let del_r = Rect::from_xywh(layout::KV_DEL_X0, top + 1, layout::KV_DEL_W, row_h - 2);

                let chk_lbl = format!("Enable {kind} {n}: {key_tag}");
                let key_lbl = format!("{kind} {n} Key");
                let del_lbl = format!("Delete {kind} {n}: {key_tag}");

                let mut chk_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE | CAP_INVOKE;
                if row.enabled {
                    chk_st |= ST_CHECKED;
                }
                tree.push_child(base_id, NID_KV_LIST, Role::Checkbox, chk_st, chk_r, &chk_lbl, "");

                let mut key_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE;
                if state.focus == FocusField::KvKey(abs) {
                    key_st |= ST_FOCUSED;
                }
                tree.push_child(
                    base_id + 1,
                    NID_KV_LIST,
                    Role::Textbox,
                    key_st,
                    key_r,
                    &key_lbl,
                    &row.key,
                );

                // Protect sensitive HTTP header values (Authorization, API keys, Cookies, Tokens)
                let val_focused = state.focus == FocusField::KvValue(abs);
                if !is_params && is_sensitive_header_key(&row.key) {
                    let val_lbl = format!("{kind} {n} Secret Value");
                    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | ST_SECRET | CAP_SET_VALUE;
                    if val_focused {
                        st |= ST_FOCUSED;
                    }
                    tree.push_child(base_id + 2, NID_KV_LIST, Role::Password, st, val_r, &val_lbl, "");
                } else {
                    let val_lbl = format!("{kind} {n} Value");
                    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE;
                    if val_focused {
                        st |= ST_FOCUSED;
                    }
                    tree.push_child(
                        base_id + 2,
                        NID_KV_LIST,
                        Role::Textbox,
                        st,
                        val_r,
                        &val_lbl,
                        &row.value,
                    );
                }

                tree.push_child(
                    base_id + 3,
                    NID_KV_LIST,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
                    del_r,
                    &del_lbl,
                    "",
                );
            }
        }
        RequestTab::Body => {
            let validity = if req.body.trim().is_empty() {
                "Empty"
            } else if is_valid_json(&req.body) {
                "Valid JSON"
            } else {
                "Invalid JSON"
            };
            tree.label_val(NID_BODY_VALIDITY, layout::BODY_BADGE_RECT, "JSON Body Status", validity);
            tree.button(NID_BTN_BODY_FORMAT, layout::BODY_FMT_BTN_RECT, "Format JSON", true, false);
            tree.button(
                NID_BTN_BODY_MINIFY,
                layout::BODY_MIN_BTN_RECT,
                "Minify JSON",
                !req.body.trim().is_empty(),
                false,
            );
            tree.button(
                NID_BTN_BODY_CLEAR,
                layout::BODY_CLR_BTN_RECT,
                "Clear Body",
                !req.body.is_empty(),
                false,
            );
            let body_preview = if req.body.trim().is_empty() {
                String::from("(empty)")
            } else {
                compact_preview(&redact_preview_secrets(&req.body))
            };
            tree.document(
                NID_DOC_BODY,
                layout::REQ_INNER_RECT,
                "Request JSON Body",
                &body_preview,
                state.focus == FocusField::Body,
            );
        }
        RequestTab::Auth => {
            let auth = &req.auth;
            let auth_modes = [
                (NID_AUTH_NONE, layout::AUTH_TYPE_RECTS[0], "Auth: None", AuthKind::None),
                (NID_AUTH_BEARER, layout::AUTH_TYPE_RECTS[1], "Auth: Bearer", AuthKind::Bearer),
                (NID_AUTH_BASIC, layout::AUTH_TYPE_RECTS[2], "Auth: Basic", AuthKind::Basic),
                (NID_AUTH_APIKEY, layout::AUTH_TYPE_RECTS[3], "Auth: API Key", AuthKind::ApiKey),
            ];
            for (nid, rect, lbl, kind) in auth_modes {
                let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
                if auth.kind == kind {
                    st |= ST_SELECTED;
                }
                tree.push(nid, Role::Button, st, rect, lbl, "");
            }
            match auth.kind {
                AuthKind::None => {
                    tree.label_val(
                        NID_AUTH_PREVIEW,
                        layout::AUTH_INFO_RECT,
                        "Auth Status",
                        "No authentication header",
                    );
                }
                AuthKind::Bearer => {
                    tree.password(
                        NID_INPUT_AUTH1,
                        layout::AUTH_FIELD1_RECT,
                        "Bearer Token",
                        state.focus == FocusField::AuthPrimary,
                    );
                    let preview = if auth.primary.trim().is_empty() {
                        "Not configured"
                    } else {
                        "Authorization: Bearer [REDACTED]"
                    };
                    tree.label_val(NID_AUTH_PREVIEW, layout::AUTH_PREVIEW_RECT, "Auth Preview", preview);
                }
                AuthKind::Basic => {
                    tree.textbox(
                        NID_INPUT_AUTH1,
                        layout::AUTH_FIELD1_RECT,
                        "Basic Auth Username",
                        &auth.primary,
                        state.focus == FocusField::AuthPrimary,
                    );
                    tree.password(
                        NID_INPUT_AUTH2,
                        layout::AUTH_FIELD2_RECT,
                        "Basic Auth Password",
                        state.focus == FocusField::AuthSecondary,
                    );
                }
                AuthKind::ApiKey => {
                    tree.password(
                        NID_INPUT_AUTH1,
                        layout::AUTH_FIELD1_RECT,
                        "API Key Value",
                        state.focus == FocusField::AuthPrimary,
                    );
                    tree.textbox(
                        NID_INPUT_AUTH2,
                        layout::AUTH_FIELD2_RECT,
                        "API Key Header Name",
                        &auth.secondary,
                        state.focus == FocusField::AuthSecondary,
                    );
                }
            }
        }
        RequestTab::Curl => {
            tree.button(NID_BTN_CURL_COPY, layout::CURL_COPY_BTN_RECT, "Copy cURL", true, false);
            let raw_curl = build_curl_command(req, state.env);
            let safe_curl = compact_preview(&redact_preview_secrets(&raw_curl));
            tree.push(
                NID_DOC_CURL,
                Role::Document,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL,
                layout::REQ_INNER_RECT,
                "Generated cURL Command",
                &safe_curl,
            );
        }
    }

    // --- Response Strip Metrics, Tabs & Viewer ---
    let status_txt = if resp.status > 0 {
        format!("{} {}", resp.status, resp.reason)
    } else {
        resp.reason.clone()
    };
    let time_txt = format!("{} ms", resp.elapsed_ms);
    let size_txt = format_size(resp.byte_len);

    tree.label_val(NID_RESP_STATUS, layout::RESP_STATUS_RECT, "Response Status", &status_txt);
    tree.label_val(NID_RESP_TIME, layout::RESP_TIME_RECT, "Response Latency", &time_txt);
    tree.label_val(NID_RESP_SIZE, layout::RESP_SIZE_RECT, "Response Size", &size_txt);
    tree.label_val(NID_RESP_SOURCE, layout::RESP_PROTO_RECT, "Response Source", &resp.source_tag);

    let resp_tabs = [
        (NID_RESP_TAB_PRETTY, layout::RESP_TAB_RECTS[0], "Response Pretty", ResponseTab::Pretty),
        (NID_RESP_TAB_RAW, layout::RESP_TAB_RECTS[1], "Response Raw", ResponseTab::Raw),
        (NID_RESP_TAB_HEADERS, layout::RESP_TAB_RECTS[2], "Response Headers", ResponseTab::Headers),
        (NID_RESP_TAB_WIRE, layout::RESP_TAB_RECTS[3], "Response Wire", ResponseTab::Wire),
    ];
    for (nid, rect, lbl, tab) in resp_tabs {
        tree.tab(nid, rect, lbl, state.resp_tab == tab, false);
    }

    tree.button(NID_BTN_RESP_COPY, layout::RESP_COPY_BTN_RECT, "Copy Response", true, false);

    let lines = state.response_display_lines();
    let total_lines = lines.len();
    let start = state.resp_scroll.min(total_lines.saturating_sub(1));
    let end = (start + layout::RESP_VISIBLE_LINES).min(total_lines);
    let visible_joined = lines
        .iter()
        .skip(start)
        .take(layout::RESP_VISIBLE_LINES)
        .cloned()
        .collect::<Vec<String>>()
        .join("\n");
    let safe_resp_preview = compact_preview(&redact_preview_secrets(&visible_joined));
    let resp_tab_name = match state.resp_tab {
        ResponseTab::Pretty => "Pretty",
        ResponseTab::Raw => "Raw",
        ResponseTab::Headers => "Headers",
        ResponseTab::Wire => "Wire",
    };
    let resp_doc_lbl = if total_lines == 0 {
        format!("Response {resp_tab_name} (empty)")
    } else {
        format!(
            "Response {resp_tab_name} ({}-{}/{total_lines})",
            start + 1,
            end
        )
    };
    let mut resp_doc_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL;
    if state.focus == FocusField::Response {
        resp_doc_st |= ST_FOCUSED;
    }
    tree.push(
        NID_DOC_RESPONSE,
        Role::Document,
        resp_doc_st,
        layout::RESP_DOC_RECT,
        &resp_doc_lbl,
        &safe_resp_preview,
    );

    tree.button(
        NID_BTN_RESP_SCROLL_UP,
        layout::RESP_SCROLL_UP_RECT,
        "Scroll Response Up",
        state.resp_scroll > 0,
        false,
    );
    tree.button(
        NID_BTN_RESP_SCROLL_DN,
        layout::RESP_SCROLL_DN_RECT,
        "Scroll Response Down",
        start + layout::RESP_VISIBLE_LINES < total_lines,
        false,
    );

    // --- Status Bar Readout (strictly redacted) ---
    let safe_status = redact_detail(&state.status_msg, false);
    tree.label_val(NID_STATUS_BAR, layout::STATUSBAR_RECT, "Status", &safe_status);

    tree
}

/// Build a semantic tree snapshot for `dispatch_action_logged` / `dispatch_semantic_act_logged`,
/// marking the target node `ST_SECRET` whenever `raw_arg` carries auth credentials or sensitive
/// header values so automatic agent logs are strictly redacted in memory and on the wire.
pub fn build_semantic_tree_for_dispatch(
    state: &AppState,
    node_id: u32,
    raw_arg: &str,
) -> SemanticTree {
    let base = build_semantic_tree(state);
    if !is_sensitive_command_text(raw_arg) {
        return base;
    }
    let mut masked = SemanticTree::new();
    for n in base.nodes() {
        let states = if n.id == node_id {
            n.states | ST_SECRET
        } else {
            n.states
        };
        masked.push_child(
            n.id,
            n.parent_id,
            n.role,
            states,
            n.rect,
            &n.label,
            &n.value,
        );
    }
    masked
}

// ============================================================================
// Scroll, Adjust, and Command Execution Helpers
// ============================================================================

fn apply_scroll_offset(current: usize, max_scroll: usize, page: usize, raw: &str) -> Option<usize> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if verb_eq(s, "up") || verb_eq(s, "dec") {
        Some(current.saturating_sub(1))
    } else if verb_eq(s, "down") || verb_eq(s, "inc") {
        Some((current + 1).min(max_scroll))
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        Some(current.saturating_sub(page.max(1)))
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        Some((current + page.max(1)).min(max_scroll))
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        Some(0)
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        Some(max_scroll)
    } else {
        parse_adjust_delta(s, current as i32, 3, 0, max_scroll as i32).map(|v| v.max(0) as usize)
    }
}

fn scroll_sidebar_arg(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let max_scroll = state
        .visible_sidebar_indices()
        .len()
        .saturating_sub(layout::SIDEBAR_VISIBLE_ROWS);
    let Some(next) = apply_scroll_offset(state.sidebar_scroll, max_scroll, layout::SIDEBAR_VISIBLE_ROWS, raw) else {
        return SemanticOutcome::Unsupported;
    };
    state.sidebar_scroll = next;
    state.status_msg = format!("Sidebar scroll {next}/{max_scroll}");
    SemanticOutcome::Ok
}

fn scroll_kv_arg(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let max_scroll = state
        .kv_rows()
        .len()
        .saturating_sub(layout::KV_VISIBLE_ROWS);
    let Some(next) = apply_scroll_offset(state.kv_scroll, max_scroll, layout::KV_VISIBLE_ROWS, raw) else {
        return SemanticOutcome::Unsupported;
    };
    state.kv_scroll = next;
    state.status_msg = format!("Table scroll {next}/{max_scroll}");
    SemanticOutcome::Ok
}

fn scroll_body_arg(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let total = state.current().body.lines().count().max(1);
    let max_scroll = total.saturating_sub(7);
    let Some(next) = apply_scroll_offset(state.body_scroll, max_scroll, 7, raw) else {
        return SemanticOutcome::Unsupported;
    };
    state.body_scroll = next;
    state.status_msg = format!("Body scroll {next}/{max_scroll}");
    SemanticOutcome::Ok
}

fn scroll_response_arg(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let max_scroll = state
        .response_display_lines()
        .len()
        .saturating_sub(layout::RESP_VISIBLE_LINES);
    let Some(next) = apply_scroll_offset(state.resp_scroll, max_scroll, layout::RESP_VISIBLE_LINES, raw) else {
        return SemanticOutcome::Unsupported;
    };
    state.resp_scroll = next;
    state.status_msg = format!("Response scroll {next}/{max_scroll}");
    SemanticOutcome::Ok
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let bytes = t.as_bytes();
        let a = bytes[0];
        let b = bytes[bytes.len() - 1];
        if (a == b'"' && b == b'"') || (a == b'\'' && b == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_key_val_args<'a>(args: &'a str) -> Option<(&'a str, &'a str)> {
    if let Some(k) = parse_kv_arg(args, "key") {
        let v = parse_kv_arg(args, "val")
            .or_else(|| parse_kv_arg(args, "value"))
            .unwrap_or("");
        return (!k.is_empty()).then_some((k, v));
    }
    let (k, rest) = parse_command_line(args);
    if k.is_empty() {
        return None;
    }
    Some((unquote_if_wrapped(k), unquote_if_wrapped(rest)))
}

fn trigger_send(state: &mut AppState) -> (SemanticOutcome, SemanticSideEffect) {
    if state.sending {
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }
    let (use_mock, resolved_url) = state.should_use_mock();
    if use_mock {
        let seq = state.mock_seq;
        state.mock_seq = state.mock_seq.saturating_add(1);
        let resp = execute_mock_request(state.current(), &resolved_url, state.env, seq);
        let status = resp.status;
        let ms = resp.elapsed_ms;
        let method = state.current().method.as_str();
        let ts = state.now_ms();
        state.sem_log.log_net(
            ts,
            "http.mock",
            method,
            &format!("{} -> {} ({}ms)", short_url_subtitle(&resolved_url), status, ms),
        );
        state.record_response(resolved_url, resp);
        (SemanticOutcome::Ok, SemanticSideEffect::None)
    } else {
        (SemanticOutcome::Ok, SemanticSideEffect::SendRequest)
    }
}

/// Execute a Semantic Control v3 command string against API Client state.
pub fn execute_command(
    state: &mut AppState,
    raw: &str,
) -> (SemanticOutcome, SemanticSideEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    if verb_eq(verb, "request.new") {
        state.add_new_request();
        let name = unquote_if_wrapped(args);
        if !name.is_empty() {
            state.rename_current(name);
        }
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "request.select") {
        let target = parse_kv_arg(args, "idx")
            .or_else(|| parse_kv_arg(args, "name"))
            .unwrap_or_else(|| unquote_if_wrapped(args));
        if target.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        if let Ok(idx) = target.parse::<usize>() {
            return if state.select_request_index(idx) {
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            } else {
                (SemanticOutcome::NotFound, SemanticSideEffect::None)
            };
        }
        let needle = target.to_ascii_lowercase();
        let found = state
            .requests
            .iter()
            .position(|r| r.name.eq_ignore_ascii_case(target))
            .or_else(|| {
                state
                    .requests
                    .iter()
                    .position(|r| r.name.to_ascii_lowercase().contains(&needle))
            });
        return match found {
            Some(idx) => {
                state.select_request_index(idx);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            None => (SemanticOutcome::NotFound, SemanticSideEffect::None),
        };
    }

    if verb_eq(verb, "request.duplicate") {
        state.duplicate_selected();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "request.delete") {
        if state.requests.len() <= 1 {
            state.delete_selected();
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.delete_selected();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "request.rename") {
        let name = parse_kv_arg(args, "name").unwrap_or_else(|| unquote_if_wrapped(args));
        return if state.rename_current(name) {
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticSideEffect::None)
        };
    }

    if verb_eq(verb, "request.save") || verb_eq(verb, "save") {
        state.status_msg = String::from("Saving collection...");
        return (SemanticOutcome::Ok, SemanticSideEffect::SaveCollection);
    }

    if verb_eq(verb, "filter") {
        let mode = parse_kv_arg(args, "mode").unwrap_or(args).trim();
        let next = if verb_eq(mode, "all") {
            SidebarFilter::All
        } else if verb_eq(mode, "saved") {
            SidebarFilter::Saved
        } else if verb_eq(mode, "history") || verb_eq(mode, "hist") {
            SidebarFilter::History
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.sidebar_filter = next;
        state.sidebar_scroll = 0;
        if next == SidebarFilter::History && !state.history.is_empty() {
            state.selected_history = Some(0);
        } else {
            state.selected_history = None;
        }
        state.status_msg = format!("Filter: {}", mode);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "history.select") {
        let raw_idx = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = raw_idx.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        return if state.select_history_index(idx) {
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        } else {
            (SemanticOutcome::NotFound, SemanticSideEffect::None)
        };
    }

    if verb_eq(verb, "method") {
        let m_str = parse_kv_arg(args, "method").unwrap_or(args).trim();
        if m_str.is_empty() || verb_eq(m_str, "next") {
            state.cycle_method();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        if verb_eq(m_str, "prev") {
            let prev = state.current().method.prev();
            state.set_method(prev);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        let Some(m) = HttpMethod::from_str_exact(m_str) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.set_method(m);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "url") {
        let val = parse_kv_arg(args, "url").unwrap_or_else(|| unquote_if_wrapped(args));
        if val.trim().is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.set_url(val);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "env") {
        let e_str = parse_kv_arg(args, "env").unwrap_or(args).trim();
        if e_str.is_empty() || verb_eq(e_str, "next") {
            state.cycle_env();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        if verb_eq(e_str, "prev") {
            let prev = state.env.prev();
            state.set_env(prev);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        let target = if verb_eq(e_str, "live") || verb_eq(e_str, "env: live") {
            Some(Environment::Live)
        } else if verb_eq(e_str, "local") || verb_eq(e_str, "env: local") {
            Some(Environment::Local)
        } else if verb_eq(e_str, "mock") || verb_eq(e_str, "env: mock") {
            Some(Environment::Mock)
        } else {
            None
        };
        let Some(env) = target else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.set_env(env);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "send") {
        return trigger_send(state);
    }

    if verb_eq(verb, "tab") {
        let t_str = parse_kv_arg(args, "tab").unwrap_or(args).trim();
        let next = if verb_eq(t_str, "params") {
            RequestTab::Params
        } else if verb_eq(t_str, "headers") {
            RequestTab::Headers
        } else if verb_eq(t_str, "body") {
            RequestTab::Body
        } else if verb_eq(t_str, "auth") {
            RequestTab::Auth
        } else if verb_eq(t_str, "curl") {
            RequestTab::Curl
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.req_tab = next;
        state.kv_scroll = 0;
        state.focus = FocusField::None;
        state.status_msg = format!("Switched to {} tab", t_str);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "resp.tab") {
        let t_str = parse_kv_arg(args, "tab").unwrap_or(args).trim();
        let next = if verb_eq(t_str, "pretty") {
            ResponseTab::Pretty
        } else if verb_eq(t_str, "raw") {
            ResponseTab::Raw
        } else if verb_eq(t_str, "headers") {
            ResponseTab::Headers
        } else if verb_eq(t_str, "wire") {
            ResponseTab::Wire
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.resp_tab = next;
        state.resp_scroll = 0;
        state.status_msg = format!("Response view: {}", t_str);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "param.add") {
        let Some((k, v)) = parse_key_val_args(args) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.req_tab = RequestTab::Params;
        return if state.upsert_param(k, v) {
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticSideEffect::None)
        };
    }

    if verb_eq(verb, "param.toggle") {
        let raw_idx = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = raw_idx.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        return if state.toggle_param_index(idx) {
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        } else {
            (SemanticOutcome::NotFound, SemanticSideEffect::None)
        };
    }

    if verb_eq(verb, "param.delete") {
        let spec = parse_kv_arg(args, "key")
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or_else(|| unquote_if_wrapped(args));
        if spec.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        return if state.delete_param_by_index_or_key(spec) {
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        } else {
            (SemanticOutcome::NotFound, SemanticSideEffect::None)
        };
    }

    if verb_eq(verb, "header.add") {
        let Some((k, v)) = parse_key_val_args(args) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.req_tab = RequestTab::Headers;
        if is_sensitive_header_key(k) {
            let ts = state.now_ms();
            state
                .sem_log
                .log_secret(ts, LogActor::Agent, NID_APP_CTL, "header.add", k);
        }
        return if state.upsert_header(k, v) {
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticSideEffect::None)
        };
    }

    if verb_eq(verb, "header.toggle") {
        let raw_idx = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = raw_idx.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        return if state.toggle_header_index(idx) {
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        } else {
            (SemanticOutcome::NotFound, SemanticSideEffect::None)
        };
    }

    if verb_eq(verb, "header.delete") {
        let spec = parse_kv_arg(args, "key")
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or_else(|| unquote_if_wrapped(args));
        if spec.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        return if state.delete_header_by_index_or_key(spec) {
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        } else {
            (SemanticOutcome::NotFound, SemanticSideEffect::None)
        };
    }

    if verb_eq(verb, "body.set") {
        let payload = parse_kv_arg(args, "body").unwrap_or_else(|| unquote_if_wrapped(args));
        state.req_tab = RequestTab::Body;
        state.set_body(payload);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "body.format") {
        state.req_tab = RequestTab::Body;
        state.format_body_json();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "body.minify") {
        state.req_tab = RequestTab::Body;
        state.minify_body_json();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "body.clear") {
        state.req_tab = RequestTab::Body;
        state.clear_body();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "auth.mode") {
        let m_str = parse_kv_arg(args, "mode").unwrap_or(args).trim();
        let kind = if verb_eq(m_str, "none") {
            AuthKind::None
        } else if verb_eq(m_str, "bearer") {
            AuthKind::Bearer
        } else if verb_eq(m_str, "basic") {
            AuthKind::Basic
        } else if verb_eq(m_str, "apikey") || verb_eq(m_str, "api_key") || verb_eq(m_str, "api-key") {
            AuthKind::ApiKey
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.req_tab = RequestTab::Auth;
        state.set_auth_kind(kind);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "auth.set") {
        let kind_arg = parse_kv_arg(args, "mode");
        if let Some(m) = kind_arg {
            let kind = if verb_eq(m, "none") {
                AuthKind::None
            } else if verb_eq(m, "bearer") {
                AuthKind::Bearer
            } else if verb_eq(m, "basic") {
                AuthKind::Basic
            } else if verb_eq(m, "apikey") || verb_eq(m, "api_key") {
                AuthKind::ApiKey
            } else {
                return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
            };
            state.set_auth_kind(kind);
        }
        if state.current().auth.kind == AuthKind::None {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        let p = parse_kv_arg(args, "primary")
            .or_else(|| parse_kv_arg(args, "token"))
            .or_else(|| parse_kv_arg(args, "user"))
            .or_else(|| parse_kv_arg(args, "key"));
        let s = parse_kv_arg(args, "secondary")
            .or_else(|| parse_kv_arg(args, "password"))
            .or_else(|| parse_kv_arg(args, "header"));
        if p.is_none() && s.is_none() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.req_tab = RequestTab::Auth;
        let mut any_ok = false;
        if let Some(pv) = p {
            any_ok |= state.set_auth_field(false, pv);
        }
        if let Some(sv) = s {
            any_ok |= state.set_auth_field(true, sv);
        }
        if any_ok {
            let ts = state.now_ms();
            let auth_lbl = state.current().auth.kind.label();
            state
                .sem_log
                .log_secret(ts, LogActor::Agent, NID_APP_CTL, "auth.set", auth_lbl);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    if verb_eq(verb, "copy.curl") {
        state.status_msg = String::from("Copying cURL command...");
        return (SemanticOutcome::Ok, SemanticSideEffect::CopyCurl);
    }

    if verb_eq(verb, "copy.response") {
        state.status_msg = String::from("Copying response...");
        return (SemanticOutcome::Ok, SemanticSideEffect::CopyResponse);
    }

    if verb_eq(verb, "scroll") {
        let (target, dir) = parse_command_line(args);
        if dir.is_empty() {
            return (scroll_response_arg(state, target), SemanticSideEffect::None);
        }
        let outcome = if verb_eq(target, "sidebar") || verb_eq(target, "list") {
            scroll_sidebar_arg(state, dir)
        } else if verb_eq(target, "kv") || verb_eq(target, "params") || verb_eq(target, "headers") {
            scroll_kv_arg(state, dir)
        } else if verb_eq(target, "body") {
            scroll_body_arg(state, dir)
        } else if verb_eq(target, "response") || verb_eq(target, "resp") {
            scroll_response_arg(state, dir)
        } else {
            SemanticOutcome::Unsupported
        };
        return (outcome, SemanticSideEffect::None);
    }

    if verb_eq(verb, "help") {
        state.status_msg = String::from(
            "Cmds: request.* filter method url env send tab resp.tab param.* header.* body.* auth.* copy.* scroll",
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state);
        state.status_msg = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "status") {
        let req = state.current();
        let resp = state.active_response();
        state.status_msg = format!(
            "[{}] {} | {} | HTTP {} | {} reqs | {} hist",
            req.method.as_str(),
            req.name,
            state.env.label(),
            resp.status,
            state.requests.len(),
            state.history.len()
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
}

/// Handle a direct OS-native `OP_SEMANTIC_ACT` request, returning both the protocol outcome
/// and any optional OS side effect (live HTTP send, disk save, or clipboard copy).
pub fn handle_semantic_act_with_effect(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                (scroll_response_arg(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            SemanticAction::Invoke => execute_command(state, "status"),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    // Sidebar ScrollArea container (88)
    if node_id == NID_SIDEBAR_LIST {
        return match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                (scroll_sidebar_arg(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => {
                state.focus = FocusField::None;
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    // KV Table ScrollArea container (89)
    if node_id == NID_KV_LIST {
        if !matches!(state.req_tab, RequestTab::Params | RequestTab::Headers) {
            return (SemanticOutcome::NotFound, SemanticSideEffect::None);
        }
        return match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                (scroll_kv_arg(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    // Sidebar collection/history list items (80..87)
    if (NID_SIDEBAR_ITEM_BASE..NID_SIDEBAR_ITEM_BASE + layout::SIDEBAR_VISIBLE_ROWS as u32)
        .contains(&node_id)
    {
        if let SemanticAction::Scroll(arg) = action {
            return (scroll_sidebar_arg(state, arg), SemanticSideEffect::None);
        }
        let vis_i = (node_id - NID_SIDEBAR_ITEM_BASE) as usize;
        let abs = state.sidebar_scroll + vis_i;
        if abs >= state.visible_sidebar_indices().len() {
            return (SemanticOutcome::NotFound, SemanticSideEffect::None);
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                if state.select_sidebar_visible(vis_i) {
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::NotFound, SemanticSideEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    // KV table row controls (90..109) — only active on Params/Headers tabs
    let kv_end = NID_KV_ROW_BASE + (layout::KV_VISIBLE_ROWS as u32) * 4;
    if (NID_KV_ROW_BASE..kv_end).contains(&node_id) {
        if !matches!(state.req_tab, RequestTab::Params | RequestTab::Headers) {
            return (SemanticOutcome::NotFound, SemanticSideEffect::None);
        }
        if let SemanticAction::Scroll(arg) = action {
            return (scroll_kv_arg(state, arg), SemanticSideEffect::None);
        }
        let rel = (node_id - NID_KV_ROW_BASE) as usize;
        let vis_i = rel / 4;
        let sub = rel % 4;
        let abs = state.kv_scroll + vis_i;
        if abs >= state.kv_rows().len() {
            return (SemanticOutcome::NotFound, SemanticSideEffect::None);
        }
        return match (sub, action) {
            (0, SemanticAction::Invoke | SemanticAction::Toggle) => {
                if state.kv_toggle_visible(vis_i) {
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::NotFound, SemanticSideEffect::None)
                }
            }
            (1, SemanticAction::Focus | SemanticAction::Invoke) => {
                state.kv_focus_cell(vis_i, false);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            (1, SemanticAction::SetValue(val)) => {
                if state.set_kv_cell(abs, false, val) {
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::NotFound, SemanticSideEffect::None)
                }
            }
            (2, SemanticAction::Focus | SemanticAction::Invoke) => {
                state.kv_focus_cell(vis_i, true);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            (2, SemanticAction::SetValue(val)) => {
                let is_secret_hdr = state.req_tab == RequestTab::Headers
                    && state
                        .kv_rows()
                        .get(abs)
                        .is_some_and(|r| is_sensitive_header_key(&r.key));
                if state.set_kv_cell(abs, true, val) {
                    if is_secret_hdr {
                        let ts = state.now_ms();
                        state.sem_log.log_secret(
                            ts,
                            LogActor::Agent,
                            node_id,
                            "set_value",
                            "Sensitive Header",
                        );
                    }
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::NotFound, SemanticSideEffect::None)
                }
            }
            (3, SemanticAction::Invoke) => {
                if state.kv_delete_visible(vis_i) {
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::NotFound, SemanticSideEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    match node_id {
        // --- Sidebar Filter Tabs ---
        NID_FILTER_ALL | NID_FILTER_SAVED | NID_FILTER_HIST => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_FILTER_ALL) as usize;
                state.sidebar_filter = SidebarFilter::from_idx(idx);
                state.sidebar_scroll = 0;
                if state.sidebar_filter == SidebarFilter::History && !state.history.is_empty() {
                    state.selected_history = Some(0);
                } else {
                    state.selected_history = None;
                }
                let lbl = match state.sidebar_filter {
                    SidebarFilter::All => "All Requests",
                    SidebarFilter::Saved => "Saved Requests",
                    SidebarFilter::History => "History",
                };
                state.status_msg = format!("Filter: {lbl}");
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },

        // --- Sidebar CRUD Buttons ---
        NID_BTN_NEW => match action {
            SemanticAction::Invoke => {
                state.add_new_request();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_DUP => match action {
            SemanticAction::Invoke => {
                state.duplicate_selected();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_DEL => match action {
            SemanticAction::Invoke => {
                if state.requests.len() <= 1 {
                    state.delete_selected();
                    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                } else {
                    state.delete_selected();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_SAVE => match action {
            SemanticAction::Invoke => {
                state.status_msg = String::from("Saving collection...");
                (SemanticOutcome::Ok, SemanticSideEffect::SaveCollection)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },

        // --- Top Bar: Method, URL, Send ---
        NID_BTN_METHOD => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.cycle_method();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                let m = HttpMethod::from_str_lossy(val);
                state.set_method(m);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                if verb_eq(s, "dec") || s.starts_with('-') {
                    let prev = state.current().method.prev();
                    state.set_method(prev);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else if verb_eq(s, "inc") || s.starts_with('+') {
                    state.cycle_method();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else if let Some(m) = HttpMethod::from_str_exact(s) {
                    state.set_method(m);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_INPUT_URL => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusField::Url;
                state.cursor = state.current().url.len();
                state.status_msg = String::from("Focused Request URL");
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.set_url(val);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_SEND => match action {
            SemanticAction::Invoke => trigger_send(state),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },

        // --- Request Tabs ---
        NID_REQ_TAB_PARAMS..=NID_REQ_TAB_CURL => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_REQ_TAB_PARAMS) as usize;
                state.req_tab = RequestTab::from_idx(idx);
                state.kv_scroll = 0;
                state.focus = FocusField::None;
                let name = match state.req_tab {
                    RequestTab::Params => "Params",
                    RequestTab::Headers => "Headers",
                    RequestTab::Body => "Body",
                    RequestTab::Auth => "Auth",
                    RequestTab::Curl => "cURL",
                };
                state.status_msg = format!("Switched to {name} tab");
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },

        // --- Environment Switcher ---
        NID_BTN_ENV => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.cycle_env();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                if verb_eq(s, "dec") || s.starts_with('-') {
                    let prev = state.env.prev();
                    state.set_env(prev);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else if verb_eq(s, "inc") || s.starts_with('+') {
                    state.cycle_env();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                }
            }
            SemanticAction::SetValue(val) => {
                let target = match val.trim().to_ascii_lowercase().as_str() {
                    "mock" | "env: mock" => Some(Environment::Mock),
                    "local" | "env: local" => Some(Environment::Local),
                    "live" | "env: live" => Some(Environment::Live),
                    _ => None,
                };
                if let Some(env) = target {
                    state.set_env(env);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },

        // --- KV Add Button ---
        NID_BTN_KV_ADD => {
            if !matches!(state.req_tab, RequestTab::Params | RequestTab::Headers) {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.kv_add_row();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }

        // --- Body Tab Controls ---
        NID_BTN_BODY_FORMAT => {
            if state.req_tab != RequestTab::Body {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.format_body_json();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NID_BTN_BODY_MINIFY => {
            if state.req_tab != RequestTab::Body {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.minify_body_json();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NID_BTN_BODY_CLEAR => {
            if state.req_tab != RequestTab::Body {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.clear_body();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NID_DOC_BODY => {
            if state.req_tab != RequestTab::Body {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus = FocusField::Body;
                    state.cursor = state.current().body.len();
                    state.status_msg = String::from("Focused Request JSON Body");
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    state.set_body(val);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    (scroll_body_arg(state, arg), SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }

        // --- Auth Tab Controls ---
        NID_AUTH_NONE..=NID_AUTH_APIKEY => {
            if state.req_tab != RequestTab::Auth {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let kind = AuthKind::from_idx((node_id - NID_AUTH_NONE) as usize);
                    state.set_auth_kind(kind);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NID_INPUT_AUTH1 => {
            if state.req_tab != RequestTab::Auth || state.current().auth.kind == AuthKind::None {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus = FocusField::AuthPrimary;
                    state.cursor = state.current().auth.primary.len();
                    state.status_msg = String::from("Focused Auth primary input");
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    if state.set_auth_field(false, val) {
                        let kind = state.current().auth.kind;
                        if matches!(kind, AuthKind::Bearer | AuthKind::ApiKey) {
                            let ts = state.now_ms();
                            state.sem_log.log_secret(
                                ts,
                                LogActor::Agent,
                                NID_INPUT_AUTH1,
                                "set_value",
                                kind.label(),
                            );
                        }
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    } else {
                        (SemanticOutcome::NotFound, SemanticSideEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NID_INPUT_AUTH2 => {
            if state.req_tab != RequestTab::Auth
                || !matches!(state.current().auth.kind, AuthKind::Basic | AuthKind::ApiKey)
            {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus = FocusField::AuthSecondary;
                    state.cursor = state.current().auth.secondary.len();
                    state.status_msg = String::from("Focused Auth secondary input");
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::SetValue(val) => {
                    if state.set_auth_field(true, val) {
                        if state.current().auth.kind == AuthKind::Basic {
                            let ts = state.now_ms();
                            state.sem_log.log_secret(
                                ts,
                                LogActor::Agent,
                                NID_INPUT_AUTH2,
                                "set_value",
                                "Basic Password",
                            );
                        }
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    } else {
                        (SemanticOutcome::NotFound, SemanticSideEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }

        // --- cURL Tab Controls ---
        NID_BTN_CURL_COPY => {
            if state.req_tab != RequestTab::Curl {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.status_msg = String::from("Copying cURL command...");
                    (SemanticOutcome::Ok, SemanticSideEffect::CopyCurl)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NID_DOC_CURL => {
            if state.req_tab != RequestTab::Curl {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.status_msg = String::from("Focused cURL preview");
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Scroll(_) => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }

        // --- Response Tabs, Copy, Scroll & Viewer ---
        NID_RESP_TAB_PRETTY..=NID_RESP_TAB_WIRE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_RESP_TAB_PRETTY) as usize;
                state.resp_tab = ResponseTab::from_idx(idx);
                state.resp_scroll = 0;
                let name = match state.resp_tab {
                    ResponseTab::Pretty => "Pretty",
                    ResponseTab::Raw => "Raw",
                    ResponseTab::Headers => "Headers",
                    ResponseTab::Wire => "Wire",
                };
                state.status_msg = format!("Response view: {name}");
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_RESP_COPY => match action {
            SemanticAction::Invoke => {
                state.status_msg = String::from("Copying response...");
                (SemanticOutcome::Ok, SemanticSideEffect::CopyResponse)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_RESP_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                state.scroll_response(-3);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Scroll(arg) => (scroll_response_arg(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_RESP_SCROLL_DN => match action {
            SemanticAction::Invoke => {
                state.scroll_response(3);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Scroll(arg) => (scroll_response_arg(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_DOC_RESPONSE => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusField::Response;
                state.status_msg = String::from("Focused Response Viewer");
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                (scroll_response_arg(state, arg), SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },

        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}

/// Pure host-testable entry point for direct `OP_SEMANTIC_ACT` dispatch.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(state, node_id, action).0
}

// ============================================================================
// Comprehensive Host Unit Tests for Semantic Control v3, Secrets & Logging
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::KvRow;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticLogger,
        SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_SECRET, ST_SELECTED,
    };

    const W: i32 = layout::WIDTH as i32;
    const H: i32 = layout::HEIGHT as i32;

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
                    Some(b'"') => self.str(),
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
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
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
                    self.str()?;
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
                        other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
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
                        other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn str(&mut self) -> Result<(), String> {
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
                                    self.i += 5;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => return Err(format!("ctrl byte {} at {}", c, self.i)),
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
        let mut p = P { b: s.as_bytes(), i: 0 };
        p.val()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_v3_valid_across_all_tabs_and_filters() {
        let mut state = AppState::new(None);

        // 1. Default state (Headers tab, All filter, Pretty response)
        let t0 = build_semantic_tree(&state);
        t0.assert_valid_v3(W, H);
        assert!(t0.len() >= 30 && t0.len() <= 96);
        assert_eq!(t0.find(NID_APP_CTL).unwrap().label, "API Client Control");
        assert_eq!(t0.find(NID_SIDEBAR_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(t0.find(NID_SIDEBAR_ITEM_BASE).unwrap().parent_id, NID_SIDEBAR_LIST);
        assert_eq!(t0.find(NID_KV_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(t0.find(NID_KV_ROW_BASE).unwrap().parent_id, NID_KV_LIST);
        assert_eq!(t0.find(NID_RESP_STATUS).unwrap().value, "200 OK");
        assert!(t0.find(NID_DOC_RESPONSE).unwrap().value.contains("apiclient"));
        assert!(t0.find(NID_STATUS_BAR).unwrap().value.contains("Loaded 7 requests"));

        // 2. Params tab
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_PARAMS, SemanticAction::Select), SemanticOutcome::Ok);
        let t_params = build_semantic_tree(&state);
        t_params.assert_valid_v3(W, H);
        assert_ne!(t_params.find(NID_REQ_TAB_PARAMS).unwrap().states & ST_SELECTED, 0);
        assert_eq!(t_params.find(NID_KV_ROW_BASE + 1).unwrap().value, "channel");
        assert_eq!(t_params.find(NID_KV_ROW_BASE + 2).unwrap().value, "stable");

        // 3. Body tab (select POST Create User -> auto-opens Body tab)
        assert_eq!(
            handle_semantic_act(&mut state, NID_SIDEBAR_ITEM_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        let t_body = build_semantic_tree(&state);
        t_body.assert_valid_v3(W, H);
        assert_eq!(t_body.find(NID_BODY_VALIDITY).unwrap().value, "Valid JSON");
        assert_eq!(t_body.find(NID_RESP_STATUS).unwrap().value, "201 Created");
        assert!(t_body.find(NID_DOC_BODY).unwrap().value.contains("ada_lovelace"));

        // 4. Auth tab across all 4 AuthKinds
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_AUTH, SemanticAction::Select), SemanticOutcome::Ok);
        for (nid, expected_kind) in [
            (NID_AUTH_NONE, AuthKind::None),
            (NID_AUTH_BEARER, AuthKind::Bearer),
            (NID_AUTH_BASIC, AuthKind::Basic),
            (NID_AUTH_APIKEY, AuthKind::ApiKey),
        ] {
            assert_eq!(handle_semantic_act(&mut state, nid, SemanticAction::Select), SemanticOutcome::Ok);
            assert_eq!(state.current().auth.kind, expected_kind);
            let t_auth = build_semantic_tree(&state);
            t_auth.assert_valid_v3(W, H);
        }

        // 5. cURL tab
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_CURL, SemanticAction::Select), SemanticOutcome::Ok);
        let t_curl = build_semantic_tree(&state);
        t_curl.assert_valid_v3(W, H);
        assert!(t_curl.find(NID_DOC_CURL).unwrap().value.contains("curl -X POST"));

        // 6. All 4 Response tabs (Pretty, Raw, Headers, Wire)
        for nid in NID_RESP_TAB_PRETTY..=NID_RESP_TAB_WIRE {
            assert_eq!(handle_semantic_act(&mut state, nid, SemanticAction::Select), SemanticOutcome::Ok);
            let t_resp = build_semantic_tree(&state);
            t_resp.assert_valid_v3(W, H);
        }

        // 7. Saved & History sidebar filters
        assert_eq!(handle_semantic_act(&mut state, NID_FILTER_SAVED, SemanticAction::Select), SemanticOutcome::Ok);
        build_semantic_tree(&state).assert_valid_v3(W, H);

        // Switch Env to Mock, send request to populate History
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_ENV, SemanticAction::SetValue("mock")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_SEND, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(state.history.len(), 1);
        assert_eq!(handle_semantic_act(&mut state, NID_FILTER_HIST, SemanticAction::Select), SemanticOutcome::Ok);
        let t_hist = build_semantic_tree(&state);
        t_hist.assert_valid_v3(W, H);
        assert!(t_hist.find(NID_SIDEBAR_ITEM_BASE).unwrap().label.contains("Create User"));
    }

    #[test]
    fn secrets_passwords_tokens_never_leak_into_semantic_tree_or_logs() {
        let mut state = AppState::new(None);
        let mut logger = SemanticLogger::new("apiclient");

        // Bearer token must use Role::Password + ST_SECRET + empty value, never leaked in Auth preview, cURL, or logs
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_AUTH, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_AUTH_BEARER, SemanticAction::Select), SemanticOutcome::Ok);
        let tree_snap = build_semantic_tree_for_dispatch(&state, NID_INPUT_AUTH1, "super_secret_bearer_999");
        assert_eq!(
            dispatch_action_logged(
                NID_INPUT_AUTH1,
                10,
                Some(SemanticAction::SetValue("super_secret_bearer_999")),
                &mut logger,
                100,
                Some(&tree_snap),
                |nid, act| handle_semantic_act(&mut state, nid, act),
            ),
            SemanticOutcome::Ok
        );
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        let t_bearer = build_semantic_tree(&state);
        t_bearer.assert_valid_v3(W, H);
        let tok_node = t_bearer.find(NID_INPUT_AUTH1).unwrap();
        assert_eq!(tok_node.role, Role::Password);
        assert_ne!(tok_node.states & ST_SECRET, 0);
        assert!(tok_node.value.is_empty());
        for n in t_bearer.nodes() {
            assert!(!n.value.contains("super_secret_bearer_999"), "leaked bearer token in node {}", n.id);
            assert!(!n.label.contains("super_secret_bearer_999"), "leaked bearer token in label {}", n.id);
        }

        // cURL tab must redact the Authorization header too
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_CURL, SemanticAction::Select), SemanticOutcome::Ok);
        let t_curl = build_semantic_tree(&state);
        t_curl.assert_valid_v3(W, H);
        for n in t_curl.nodes() {
            assert!(!n.value.contains("super_secret_bearer_999"), "leaked bearer in cURL node {}", n.id);
        }

        // Basic Auth: username is Textbox, password is Password (empty value)
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_AUTH, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_AUTH_BASIC, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_INPUT_AUTH1, SemanticAction::SetValue("alice")), SemanticOutcome::Ok);
        let basic_snap = build_semantic_tree_for_dispatch(&state, NID_INPUT_AUTH2, "hunter2_pw");
        assert_eq!(
            dispatch_action_logged(
                NID_INPUT_AUTH2,
                11,
                Some(SemanticAction::SetValue("hunter2_pw")),
                &mut logger,
                200,
                Some(&basic_snap),
                |nid, act| handle_semantic_act(&mut state, nid, act),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        let t_basic = build_semantic_tree(&state);
        t_basic.assert_valid_v3(W, H);
        assert_eq!(t_basic.find(NID_INPUT_AUTH1).unwrap().role, Role::Textbox);
        assert_eq!(t_basic.find(NID_INPUT_AUTH1).unwrap().value, "alice");
        assert_eq!(t_basic.find(NID_INPUT_AUTH2).unwrap().role, Role::Password);
        assert!(t_basic.find(NID_INPUT_AUTH2).unwrap().value.is_empty());
        for n in t_basic.nodes() {
            assert!(!n.value.contains("hunter2_pw"), "leaked basic password in node {}", n.id);
        }

        // API Key Auth via NID_APP_CTL command (`auth.set`) must redact in logger!
        let cmd_secret = "auth.set mode=apikey primary=sk_live_secret_xyz secondary=X-API-Key";
        let cmd_snap = build_semantic_tree_for_dispatch(&state, NID_APP_CTL, cmd_secret);
        assert_eq!(
            dispatch_action_logged(
                NID_APP_CTL,
                12,
                Some(SemanticAction::Command(cmd_secret)),
                &mut logger,
                300,
                Some(&cmd_snap),
                |nid, act| handle_semantic_act(&mut state, nid, act),
            ),
            SemanticOutcome::Ok
        );
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        let t_apikey = build_semantic_tree(&state);
        t_apikey.assert_valid_v3(W, H);
        assert_eq!(t_apikey.find(NID_INPUT_AUTH1).unwrap().role, Role::Password);
        assert!(t_apikey.find(NID_INPUT_AUTH1).unwrap().value.is_empty());
        assert_eq!(t_apikey.find(NID_INPUT_AUTH2).unwrap().role, Role::Textbox);
        assert_eq!(t_apikey.find(NID_INPUT_AUTH2).unwrap().value, "X-API-Key");

        // Sensitive custom header via `header.add` command must also redact!
        let hdr_cmd = "header.add key=X-Api-Key val=secret_header_value_777";
        let hdr_snap = build_semantic_tree_for_dispatch(&state, NID_APP_CTL, hdr_cmd);
        assert_eq!(
            dispatch_action_logged(
                NID_APP_CTL,
                13,
                Some(SemanticAction::Command(hdr_cmd)),
                &mut logger,
                400,
                Some(&hdr_snap),
                |nid, act| handle_semantic_act(&mut state, nid, act),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        // Sensitive custom header in Headers KV table must emit Role::Password
        state.current_mut().headers.insert(0, KvRow::new("Authorization", "Bearer top_secret_hdr"));
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_HEADERS, SemanticAction::Select), SemanticOutcome::Ok);
        let t_hdr = build_semantic_tree(&state);
        t_hdr.assert_valid_v3(W, H);
        let hdr_val_node = t_hdr.find(NID_KV_ROW_BASE + 2).unwrap();
        assert_eq!(hdr_val_node.role, Role::Password);
        assert_ne!(hdr_val_node.states & ST_SECRET, 0);
        assert!(hdr_val_node.value.is_empty());

        // Response Wire tab must also redact Authorization header tokens
        assert_eq!(handle_semantic_act(&mut state, NID_SIDEBAR_ITEM_BASE + 1, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_RESP_TAB_WIRE, SemanticAction::Select), SemanticOutcome::Ok);
        let t_wire = build_semantic_tree(&state);
        t_wire.assert_valid_v3(W, H);
        for n in t_wire.nodes() {
            assert!(
                !n.value.contains("fmos_live_demo_token_94a2c"),
                "leaked token in wire response node {}",
                n.id
            );
        }

        // Verify zero plaintext secret anywhere in logger or state.sem_log
        for secret in [
            "super_secret_bearer_999",
            "hunter2_pw",
            "sk_live_secret_xyz",
            "secret_header_value_777",
            "top_secret_hdr",
        ] {
            for e in logger.entries().iter().chain(state.sem_log.entries().iter()) {
                assert!(!e.detail.contains(secret), "leaked secret {secret} in log detail {:?}", e);
                assert!(!e.target.contains(secret), "leaked secret {secret} in log target {:?}", e);
            }
        }
    }

    #[test]
    fn interactive_labels_are_unique_even_with_duplicates() {
        let mut state = AppState::new(None);
        state.duplicate_selected();
        state.selected = 0;
        state.duplicate_selected();

        let tree = build_semantic_tree(&state);
        tree.assert_valid_v3(W, H);
        let mut labels: Vec<&str> = Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label.as_str()),
                    "duplicate interactive label '{}' on node {}",
                    n.label,
                    n.id
                );
                labels.push(n.label.as_str());
            }
        }
        assert!(labels.len() >= 25);
    }

    #[test]
    fn semantic_actions_all_eight_variants_and_commands() {
        let mut state = AppState::new(None);

        // Unknown ID -> NotFound
        assert_eq!(handle_semantic_act(&mut state, 999999, SemanticAction::Invoke), SemanticOutcome::NotFound);
        // Inactive tab control -> NotFound
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_BODY_FORMAT, SemanticAction::Invoke), SemanticOutcome::NotFound);
        // Unsupported action on valid button -> Unsupported
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_NEW, SemanticAction::SetValue("x")), SemanticOutcome::Unsupported);

        // Adjust on Method & Env buttons
        assert_eq!(state.current().method, HttpMethod::Get);
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_METHOD, SemanticAction::Adjust("inc")), SemanticOutcome::Ok);
        assert_eq!(state.current().method, HttpMethod::Post);
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_METHOD, SemanticAction::Adjust("dec")), SemanticOutcome::Ok);
        assert_eq!(state.current().method, HttpMethod::Get);
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_ENV, SemanticAction::Adjust("+1")), SemanticOutcome::Ok);
        assert_eq!(state.env, Environment::Local);
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_ENV, SemanticAction::Adjust("-1")), SemanticOutcome::Ok);
        assert_eq!(state.env, Environment::Live);

        // NID_APP_CTL Command + SetValue fallback across every command family
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::SetValue("env mock")), SemanticOutcome::Ok);
        assert_eq!(state.env, Environment::Mock);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("request.new \"Smoke API\"")), SemanticOutcome::Ok);
        assert_eq!(state.current().name, "Smoke API");
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("request.rename \"Smoke v2\"")), SemanticOutcome::Ok);
        assert_eq!(state.current().name, "Smoke v2");
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("method POST")), SemanticOutcome::Ok);
        assert_eq!(state.current().method, HttpMethod::Post);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("url mock://sandbox.local/v2/echo?a=1")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("param.add key=b val=2")), SemanticOutcome::Ok);
        assert_eq!(state.params_cache.len(), 2);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("param.toggle 0")), SemanticOutcome::Ok);
        assert!(!state.params_cache[0].enabled);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("param.delete a")), SemanticOutcome::Ok);
        assert_eq!(state.params_cache.len(), 1);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("header.add key=X-Test val=42")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("header.toggle 0")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("header.delete X-Test")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("body.set {\"ok\":true}")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("body.format")), SemanticOutcome::Ok);
        assert!(state.current().body.contains('\n'));
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("body.minify")), SemanticOutcome::Ok);
        assert_eq!(state.current().body, "{\"ok\":true}");
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("send")), SemanticOutcome::Ok);
        assert_eq!(state.history.len(), 1);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("filter history")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("history.select 0")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("filter all")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("request.select 0")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("tab curl")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("resp.tab wire")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("auth.mode bearer")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("body.clear")), SemanticOutcome::Ok);
        assert!(state.current().body.is_empty());

        // Scroll actions on ScrollArea, Document, and Command
        assert_eq!(handle_semantic_act(&mut state, NID_DOC_RESPONSE, SemanticAction::Scroll("down")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_DOC_RESPONSE, SemanticAction::Scroll("top")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_SIDEBAR_LIST, SemanticAction::Scroll("down")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_SIDEBAR_LIST, SemanticAction::Scroll("top")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("scroll response down")), SemanticOutcome::Ok);

        // Side-effect commands: save, copy.curl, copy.response
        assert_eq!(
            handle_semantic_act_with_effect(&mut state, NID_APP_CTL, SemanticAction::Command("request.save")),
            (SemanticOutcome::Ok, SemanticSideEffect::SaveCollection)
        );
        assert_eq!(
            handle_semantic_act_with_effect(&mut state, NID_APP_CTL, SemanticAction::Command("copy.curl")),
            (SemanticOutcome::Ok, SemanticSideEffect::CopyCurl)
        );
        assert_eq!(
            handle_semantic_act_with_effect(&mut state, NID_APP_CTL, SemanticAction::Command("copy.response")),
            (SemanticOutcome::Ok, SemanticSideEffect::CopyResponse)
        );

        // help, schema, status
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("help")), SemanticOutcome::Ok);
        assert!(state.status_msg.contains("Cmds:"));
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("schema")), SemanticOutcome::Ok);
        assert!(state.status_msg.contains("Schema v3:"));
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("status")), SemanticOutcome::Ok);
        assert!(state.status_msg.contains("HTTP"));

        // Duplicate & delete via command
        let before = state.requests.len();
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("request.duplicate")), SemanticOutcome::Ok);
        assert_eq!(state.requests.len(), before + 1);
        assert_eq!(handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("request.delete")), SemanticOutcome::Ok);
        assert_eq!(state.requests.len(), before);

        // Focus & Toggle
        assert_eq!(handle_semantic_act(&mut state, NID_DOC_RESPONSE, SemanticAction::Focus), SemanticOutcome::Ok);
        assert_ne!(build_semantic_tree(&state).find(NID_DOC_RESPONSE).unwrap().states & ST_FOCUSED, 0);
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_HEADERS, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_KV_ROW_BASE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(build_semantic_tree(&state).find(NID_KV_ROW_BASE).unwrap().states & ST_CHECKED, 0);

        build_semantic_tree(&state).assert_valid_v3(W, H);
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_contract() {
        let mut state = AppState::new(None);
        assert_eq!(state.sem_log.entries()[0].verb, "app.start");

        // Dispatch SetValue fallback on NID_APP_CTL through dispatch_action_logged
        let snap = build_semantic_tree_for_dispatch(&state, NID_APP_CTL, "env mock");
        let mut logger = SemanticLogger::new("apiclient");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("env mock")),
            &mut logger,
            500,
            Some(&snap),
            |nid, act| handle_semantic_act(&mut state, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "API Client Control");

        assert_logger_bounded_and_redacted(&mut state.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let state = AppState::new(None);
        let json = schema_json(&state);
        assert!(json.len() <= SCHEMA_JSON_MAX, "schema exceeded 8 KiB: {}", json.len());
        validate_json(&json).expect("schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"apiclient\""));
        for c in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", c.verb);
            assert!(json.contains(&needle), "schema missing verb {}", c.verb);
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&AppState::new(None))"
        );
    }

    #[test]
    fn keyboard_focus_cycle_and_sidebar_navigation_work_cleanly() {
        let mut state = AppState::new(None);
        assert_eq!(state.focus, FocusField::None);

        state.cycle_focus(false);
        assert_eq!(state.focus, FocusField::Url);
        state.cycle_focus(false);
        assert_eq!(state.focus, FocusField::KvKey(0));
        state.cycle_focus(false);
        assert_eq!(state.focus, FocusField::KvValue(0));

        state.cycle_focus(true);
        assert_eq!(state.focus, FocusField::KvKey(0));
        state.cycle_focus(true);
        assert_eq!(state.focus, FocusField::Url);

        state.env = Environment::Mock;
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_SEND, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_SIDEBAR_ITEM_BASE + 1, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_SEND, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_FILTER_HIST, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(state.selected_history, Some(0));
        assert!(state.select_sidebar_step(1));
        assert_eq!(state.sidebar_filter, SidebarFilter::History);
        assert_eq!(state.selected_history, Some(1));
    }
}
