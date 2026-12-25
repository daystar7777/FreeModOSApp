//! OS-Native Semantic UI tree builder and direct `OP_SEMANTIC_ACT` handler for API Client.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Uses the exact window-local `Rect`s painted by `ui.rs` so screen-coordinate translation
//! and direct semantic actions stay 100% synchronized.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use gui_core::Rect;

use crate::engine::{
    build_curl_command, execute_mock_request, format_size, is_sensitive_header_key, is_valid_json,
    redact_sensitive_text, resolve_template, short_url_subtitle, AppState, AuthKind, Environment,
    FocusField, HttpMethod, RequestTab, ResponseTab, SidebarFilter,
};
use crate::layout;

// ============================================================================
// Stable Semantic Node IDs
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

/// Build the complete, deterministic OS-native Semantic UI tree for the current app state.
pub fn build_semantic_tree(state: &AppState) -> SemanticTree {
    let mut tree = SemanticTree::new();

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

    // Visible Sidebar Rows
    let indices = state.visible_sidebar_indices();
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
                tree.list_item(nid, row_rect, &lbl, &val, state.selected_history == Some(idx));
            }
        } else if let Some(req) = state.requests.get(idx) {
            let base_lbl = format!("[{}] {}", req.method.as_str(), req.name);
            let lbl = if seen_sidebar_labels.contains(&base_lbl) {
                format!("{base_lbl} (#{})", abs + 1)
            } else {
                base_lbl
            };
            seen_sidebar_labels.push(lbl.clone());
            let sub = short_url_subtitle(&resolve_template(&req.url, state.env));
            tree.list_item(nid, row_rect, &lbl, &sub, state.selected == idx);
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
    let req = state.current();
    let method_lbl = format!("Method: {}", req.method.as_str());
    tree.button(NID_BTN_METHOD, layout::METHOD_BTN_RECT, &method_lbl, true, false);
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

    tree.button(
        NID_BTN_ENV,
        layout::ENV_BTN_RECT,
        state.env.label(),
        true,
        false,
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

                tree.checkbox(base_id, chk_r, &chk_lbl, row.enabled, true);
                tree.textbox(
                    base_id + 1,
                    key_r,
                    &key_lbl,
                    &row.key,
                    state.focus == FocusField::KvKey(abs),
                );
                // Protect sensitive HTTP header values (Authorization, API keys, Cookies, Tokens)
                let val_focused = state.focus == FocusField::KvValue(abs);
                if !is_params && is_sensitive_header_key(&row.key) {
                    let val_lbl = format!("{kind} {n} Secret Value");
                    tree.password(base_id + 2, val_r, &val_lbl, val_focused);
                } else {
                    let val_lbl = format!("{kind} {n} Value");
                    tree.textbox(base_id + 2, val_r, &val_lbl, &row.value, val_focused);
                }
                tree.button(base_id + 3, del_r, &del_lbl, true, false);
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
                compact_preview(&req.body)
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
                tree.button(nid, rect, lbl, true, auth.kind == kind);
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
            let safe_curl = compact_preview(&redact_sensitive_text(&raw_curl));
            tree.document(
                NID_DOC_CURL,
                layout::REQ_INNER_RECT,
                "Generated cURL Command",
                &safe_curl,
                false,
            );
        }
    }

    // --- Response Strip Metrics, Tabs & Viewer ---
    let resp = state.active_response();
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
    let safe_resp_preview = match state.resp_tab {
        ResponseTab::Headers | ResponseTab::Wire => {
            compact_preview(&redact_sensitive_text(&visible_joined))
        }
        _ => compact_preview(&visible_joined),
    };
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
    tree.document(
        NID_DOC_RESPONSE,
        layout::RESP_DOC_RECT,
        &resp_doc_lbl,
        &safe_resp_preview,
        state.focus == FocusField::Response,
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

    // --- Status Bar Readout ---
    tree.label_val(NID_STATUS_BAR, layout::STATUSBAR_RECT, "Status", &state.status_msg);

    tree
}

/// Handle a direct OS-native `OP_SEMANTIC_ACT` request, returning both the protocol outcome
/// and any optional OS side effect (live HTTP send, disk save, or clipboard copy).
pub fn handle_semantic_act_with_effect(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    // Sidebar collection/history list items (80..87)
    if (NID_SIDEBAR_ITEM_BASE..NID_SIDEBAR_ITEM_BASE + layout::SIDEBAR_VISIBLE_ROWS as u32)
        .contains(&node_id)
    {
        let vis_i = (node_id - NID_SIDEBAR_ITEM_BASE) as usize;
        let abs = state.sidebar_scroll + vis_i;
        if abs >= state.visible_sidebar_indices().len() {
            return (SemanticOutcome::NotFound, SemanticSideEffect::None);
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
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
                if state.set_kv_cell(abs, true, val) {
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
            SemanticAction::Invoke => {
                if state.sending {
                    return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
                }
                let (use_mock, resolved_url) = state.should_use_mock();
                if use_mock {
                    let seq = state.mock_seq;
                    state.mock_seq = state.mock_seq.saturating_add(1);
                    let resp = execute_mock_request(state.current(), &resolved_url, state.env, seq);
                    state.record_response(resolved_url, resp);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::Ok, SemanticSideEffect::SendRequest)
                }
            }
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
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_BTN_RESP_SCROLL_DN => match action {
            SemanticAction::Invoke => {
                state.scroll_response(3);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NID_DOC_RESPONSE => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusField::Response;
                state.status_msg = String::from("Focused Response Viewer");
                (SemanticOutcome::Ok, SemanticSideEffect::None)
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
// Comprehensive Host Unit Tests for Semantic UI, Secrets & Direct Actions
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{Role, ST_CHECKED, ST_FOCUSED, ST_SECRET, ST_SELECTED};
    use crate::engine::KvRow;

    const W: i32 = layout::WIDTH as i32;
    const H: i32 = layout::HEIGHT as i32;

    #[test]
    fn semantic_tree_valid_across_all_tabs_and_filters() {
        let mut state = AppState::new(None);

        // 1. Default state (Headers tab, All filter, Pretty response)
        let t0 = build_semantic_tree(&state);
        t0.assert_valid(W, H);
        assert!(t0.len() >= 30 && t0.len() <= 96);
        assert_eq!(t0.find(NID_RESP_STATUS).unwrap().value, "200 OK");
        assert!(t0.find(NID_DOC_RESPONSE).unwrap().value.contains("apiclient"));
        assert!(t0.find(NID_STATUS_BAR).unwrap().value.contains("Loaded 7 requests"));

        // 2. Params tab
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_PARAMS, SemanticAction::Select), SemanticOutcome::Ok);
        let t_params = build_semantic_tree(&state);
        t_params.assert_valid(W, H);
        assert_ne!(t_params.find(NID_REQ_TAB_PARAMS).unwrap().states & ST_SELECTED, 0);
        assert_eq!(t_params.find(NID_KV_ROW_BASE + 1).unwrap().value, "channel");
        assert_eq!(t_params.find(NID_KV_ROW_BASE + 2).unwrap().value, "stable");

        // 3. Body tab (select POST Create User -> auto-opens Body tab)
        assert_eq!(
            handle_semantic_act(&mut state, NID_SIDEBAR_ITEM_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        let t_body = build_semantic_tree(&state);
        t_body.assert_valid(W, H);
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
            t_auth.assert_valid(W, H);
        }

        // 5. cURL tab
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_CURL, SemanticAction::Select), SemanticOutcome::Ok);
        let t_curl = build_semantic_tree(&state);
        t_curl.assert_valid(W, H);
        assert!(t_curl.find(NID_DOC_CURL).unwrap().value.contains("curl -X POST"));

        // 6. All 4 Response tabs (Pretty, Raw, Headers, Wire)
        for nid in NID_RESP_TAB_PRETTY..=NID_RESP_TAB_WIRE {
            assert_eq!(handle_semantic_act(&mut state, nid, SemanticAction::Select), SemanticOutcome::Ok);
            let t_resp = build_semantic_tree(&state);
            t_resp.assert_valid(W, H);
        }

        // 7. Saved & History sidebar filters
        assert_eq!(handle_semantic_act(&mut state, NID_FILTER_SAVED, SemanticAction::Select), SemanticOutcome::Ok);
        build_semantic_tree(&state).assert_valid(W, H);

        // Switch Env to Mock, send request to populate History
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_ENV, SemanticAction::SetValue("mock")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_SEND, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(state.history.len(), 1);
        assert_eq!(handle_semantic_act(&mut state, NID_FILTER_HIST, SemanticAction::Select), SemanticOutcome::Ok);
        let t_hist = build_semantic_tree(&state);
        t_hist.assert_valid(W, H);
        assert!(t_hist.find(NID_SIDEBAR_ITEM_BASE).unwrap().label.contains("Create User"));
    }

    #[test]
    fn secrets_passwords_tokens_never_leak_into_semantic_tree() {
        let mut state = AppState::new(None);

        // Bearer token must use Role::Password + ST_SECRET + empty value, never leaked in Auth preview or cURL
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_AUTH, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_AUTH_BEARER, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(
            handle_semantic_act(&mut state, NID_INPUT_AUTH1, SemanticAction::SetValue("super_secret_bearer_999")),
            SemanticOutcome::Ok
        );
        let t_bearer = build_semantic_tree(&state);
        t_bearer.assert_valid(W, H);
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
        t_curl.assert_valid(W, H);
        for n in t_curl.nodes() {
            assert!(!n.value.contains("super_secret_bearer_999"), "leaked bearer in cURL node {}", n.id);
        }

        // Basic Auth: username is Textbox, password is Password (empty value)
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_AUTH, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_AUTH_BASIC, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_INPUT_AUTH1, SemanticAction::SetValue("alice")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_INPUT_AUTH2, SemanticAction::SetValue("hunter2_pw")), SemanticOutcome::Ok);
        let t_basic = build_semantic_tree(&state);
        t_basic.assert_valid(W, H);
        assert_eq!(t_basic.find(NID_INPUT_AUTH1).unwrap().role, Role::Textbox);
        assert_eq!(t_basic.find(NID_INPUT_AUTH1).unwrap().value, "alice");
        assert_eq!(t_basic.find(NID_INPUT_AUTH2).unwrap().role, Role::Password);
        assert!(t_basic.find(NID_INPUT_AUTH2).unwrap().value.is_empty());
        for n in t_basic.nodes() {
            assert!(!n.value.contains("hunter2_pw"), "leaked basic password in node {}", n.id);
        }

        // API Key Auth: key value is Password (empty), header name is Textbox
        assert_eq!(handle_semantic_act(&mut state, NID_AUTH_APIKEY, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_INPUT_AUTH1, SemanticAction::SetValue("sk_live_secret_xyz")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_INPUT_AUTH2, SemanticAction::SetValue("X-API-Key")), SemanticOutcome::Ok);
        let t_apikey = build_semantic_tree(&state);
        t_apikey.assert_valid(W, H);
        assert_eq!(t_apikey.find(NID_INPUT_AUTH1).unwrap().role, Role::Password);
        assert!(t_apikey.find(NID_INPUT_AUTH1).unwrap().value.is_empty());
        assert_eq!(t_apikey.find(NID_INPUT_AUTH2).unwrap().role, Role::Textbox);
        assert_eq!(t_apikey.find(NID_INPUT_AUTH2).unwrap().value, "X-API-Key");

        // Sensitive custom header in Headers KV table must also emit Role::Password
        state.current_mut().headers.insert(0, KvRow::new("Authorization", "Bearer top_secret_hdr"));
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_HEADERS, SemanticAction::Select), SemanticOutcome::Ok);
        let t_hdr = build_semantic_tree(&state);
        t_hdr.assert_valid(W, H);
        let hdr_val_node = t_hdr.find(NID_KV_ROW_BASE + 2).unwrap();
        assert_eq!(hdr_val_node.role, Role::Password);
        assert_ne!(hdr_val_node.states & ST_SECRET, 0);
        assert!(hdr_val_node.value.is_empty());
        // Response Wire tab must also redact Authorization header tokens
        assert_eq!(handle_semantic_act(&mut state, NID_SIDEBAR_ITEM_BASE + 1, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut state, NID_RESP_TAB_WIRE, SemanticAction::Select), SemanticOutcome::Ok);
        let t_wire = build_semantic_tree(&state);
        t_wire.assert_valid(W, H);
        for n in t_wire.nodes() {
            assert!(
                !n.value.contains("fmos_live_demo_token_94a2c"),
                "leaked token in wire response node {}",
                n.id
            );
        }
    }

    #[test]
    fn interactive_labels_are_unique_even_with_duplicates() {
        use app_semantic::ST_INTERACTIVE;

        let mut state = AppState::new(None);
        // Duplicate Store Catalog twice to verify sidebar label disambiguation
        state.duplicate_selected();
        state.selected = 0;
        state.duplicate_selected();

        let tree = build_semantic_tree(&state);
        tree.assert_valid(W, H);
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
    fn semantic_actions_invoke_select_toggle_setvalue_focus_and_notfound() {
        let mut state = AppState::new(None);

        // Unknown ID -> NotFound
        assert_eq!(handle_semantic_act(&mut state, 999999, SemanticAction::Invoke), SemanticOutcome::NotFound);

        // Inactive tab control -> NotFound (currently on Headers tab, Body Format not mounted)
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_BODY_FORMAT, SemanticAction::Invoke), SemanticOutcome::NotFound);

        // Unsupported action on valid button -> Unsupported
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_NEW, SemanticAction::SetValue("x")), SemanticOutcome::Unsupported);

        // Invoke Method cycle & Toggle Environment
        assert_eq!(state.current().method, HttpMethod::Get);
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_METHOD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(state.current().method, HttpMethod::Post);
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_ENV, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(state.env, Environment::Local);

        // SetValue on URL updates URL & syncs Params automatically
        assert_eq!(
            handle_semantic_act(
                &mut state,
                NID_INPUT_URL,
                SemanticAction::SetValue("mock://sandbox.local/v2/items?limit=25&page=2")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.params_cache.len(), 2);
        assert_eq!(state.params_cache[0].key, "limit");
        assert_eq!(state.params_cache[0].value, "25");

        // Toggle KV checkbox on Headers row 0
        assert!(state.current().headers[0].enabled);
        assert_eq!(handle_semantic_act(&mut state, NID_KV_ROW_BASE, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!state.current().headers[0].enabled);
        let t_unchecked = build_semantic_tree(&state);
        assert_eq!(t_unchecked.find(NID_KV_ROW_BASE).unwrap().states & ST_CHECKED, 0);

        // SetValue on Body document + Format/Minify
        assert_eq!(handle_semantic_act(&mut state, NID_REQ_TAB_BODY, SemanticAction::Select), SemanticOutcome::Ok);
        assert_eq!(
            handle_semantic_act(&mut state, NID_DOC_BODY, SemanticAction::SetValue(r#"{"hello":"world","n":7}"#)),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_BODY_FORMAT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(state.current().body.contains('\n'));
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_BODY_MINIFY, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(state.current().body, r#"{"hello":"world","n":7}"#);

        // Invoke Send on mock:// URL executes mock responder and updates response & status nodes
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_SEND, SemanticAction::Invoke), SemanticOutcome::Ok);
        let t_sent = build_semantic_tree(&state);
        t_sent.assert_valid(W, H);
        assert_eq!(t_sent.find(NID_RESP_STATUS).unwrap().value, "201 Created");
        assert_eq!(t_sent.find(NID_RESP_SOURCE).unwrap().value, "Mock");
        assert!(t_sent.find(NID_DOC_RESPONSE).unwrap().value.contains("freemodos-mock"));

        // Focus action on Response Viewer
        assert_eq!(handle_semantic_act(&mut state, NID_DOC_RESPONSE, SemanticAction::Focus), SemanticOutcome::Ok);
        assert_eq!(state.focus, FocusField::Response);
        let t_foc = build_semantic_tree(&state);
        assert_ne!(t_foc.find(NID_DOC_RESPONSE).unwrap().states & ST_FOCUSED, 0);

        // Invoke New + Duplicate + Delete request buttons
        let count_before = state.requests.len();
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_NEW, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(state.requests.len(), count_before + 1);
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_DUP, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(state.requests.len(), count_before + 2);
        assert_eq!(handle_semantic_act(&mut state, NID_BTN_DEL, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(state.requests.len(), count_before + 1);
    }

    #[test]
    fn keyboard_focus_cycle_and_sidebar_navigation_work_cleanly() {
        let mut state = AppState::new(None);
        assert_eq!(state.focus, FocusField::None);

        // Tab forward from None -> Url -> KvKey(0) -> KvValue(0) ...
        state.cycle_focus(false);
        assert_eq!(state.focus, FocusField::Url);
        state.cycle_focus(false);
        assert_eq!(state.focus, FocusField::KvKey(0));
        state.cycle_focus(false);
        assert_eq!(state.focus, FocusField::KvValue(0));

        // Shift+Tab back -> KvKey(0) -> Url
        state.cycle_focus(true);
        assert_eq!(state.focus, FocusField::KvKey(0));
        state.cycle_focus(true);
        assert_eq!(state.focus, FocusField::Url);

        // Sidebar step respects History filter instead of resetting to All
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
