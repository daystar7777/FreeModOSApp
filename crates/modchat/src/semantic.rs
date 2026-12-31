//! Cross-target OS-Native Semantic Control v3 tree builder, command schema, and
//! `OP_SEMANTIC_ACT` router for ModChat AI.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    contains_secret_pattern, format_schema_json, parse_adjust_delta, parse_command_line,
    parse_kv_arg, verb_eq, CommandSpec, LogActor, SemanticAction, SemanticLogger, SemanticOutcome,
    SemanticTree, ST_SECRET,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::engine::{
    estimate_tokens, AppState, ProviderKind, Role, TransportMode, MAX_TOKENS_STEPS, QUICK_PROMPTS,
    SYSTEM_PRESETS,
};
use crate::layout::{
    truncate_ellipsis, EndpointField, InspectorSubTab, Layout, Tab, MAIN_LEFT, MAX_VISIBLE_THREADS,
    TOOLBAR_Y, WIN_W,
};

// ---------------------------------------------------------------------------
// Stable, readable semantic node IDs (NID_APP_CTL = 1 is reserved)
// ---------------------------------------------------------------------------

// Tabs & sub-navigation (10..29)
pub const NODE_TAB_CHAT: u32 = 10;
pub const NODE_TAB_ENDPOINTS: u32 = 11;
pub const NODE_TAB_INSPECTOR: u32 = 12;

pub const NODE_INSP_SUB_REQUEST: u32 = 15;
pub const NODE_INSP_SUB_RESPONSE: u32 = 16;
pub const NODE_INSP_SUB_TRACE: u32 = 17;

pub const NODE_COPY_INSPECTOR: u32 = 25;
pub const NODE_INSP_SCROLL_UP: u32 = 26;
pub const NODE_INSP_SCROLL_DOWN: u32 = 27;

// Toolbar, sidebar & tab action buttons / checkboxes (30..59)
pub const NODE_PROVIDER_CYCLE: u32 = 30;
pub const NODE_TRANSPORT_TOGGLE: u32 = 31;
pub const NODE_NEW_CHAT: u32 = 32;
pub const NODE_THREAD_PREV: u32 = 33;
pub const NODE_THREAD_NEXT: u32 = 34;
pub const NODE_THREAD_DELETE_ACTIVE: u32 = 35;

pub const NODE_COPY_LAST: u32 = 36;
pub const NODE_CLEAR_CHAT: u32 = 37;
pub const NODE_SAVE_NOW: u32 = 38;
pub const NODE_CHAT_SCROLL_UP: u32 = 39;
pub const NODE_CHAT_SCROLL_DOWN: u32 = 40;
pub const NODE_QUICK_CHIP_BASE: u32 = 41; // 41..=43
pub const NODE_SEND_BTN: u32 = 44;

pub const NODE_PROVIDER_CARD_BASE: u32 = 45; // 45..=47
pub const NODE_MODE_OFFLINE: u32 = 48;
pub const NODE_MODE_LIVE: u32 = 49;
pub const NODE_INSECURE_TLS: u32 = 50;
pub const NODE_TOGGLE_SHOW_KEY: u32 = 51;
pub const NODE_TEMP_DEC: u32 = 52;
pub const NODE_TEMP_INC: u32 = 53;
pub const NODE_MAX_TOK_DEC: u32 = 54;
pub const NODE_MAX_TOK_INC: u32 = 55;
pub const NODE_TEST_ENDPOINT: u32 = 56;
pub const NODE_SAVE_CONFIG: u32 = 57;
pub const NODE_RESET_PROVIDER: u32 = 58;
pub const NODE_JUMP_INSPECTOR: u32 = 59;

// Textboxes, inputs & containers (60..79)
pub const NODE_COMPOSER: u32 = 60;
pub const NODE_EP_URL: u32 = 61;
pub const NODE_EP_MODEL: u32 = 62;
pub const NODE_EP_API_KEY: u32 = 63; // Password role (ST_SECRET, always empty value)
pub const NODE_EP_SYSTEM: u32 = 64;
pub const NODE_THREAD_SCROLL: u32 = 70; // ScrollArea parent for visible thread list rows

// Visible list items (80..119)
pub const NODE_THREAD_ROW_BASE: u32 = 80; // 80..=84
pub const NODE_PRESET_BASE: u32 = 90; // 90..=93

// Readouts, sliders, panels & status outputs (120..139)
pub const NODE_STATUS_BAR: u32 = 120;
pub const NODE_ACTIVE_SESSION: u32 = 121;
pub const NODE_CHAT_HEADER: u32 = 122;
pub const NODE_CHAT_MODEL_BADGE: u32 = 123;
pub const NODE_CHAT_TOKEN_BUDGET: u32 = 124;
pub const NODE_CHAT_FEED_DOC: u32 = 125;
pub const NODE_CHAT_LAST_REPLY: u32 = 126;
pub const NODE_CHAT_LAST_USER: u32 = 127;
pub const NODE_EP_TEMP_VAL: u32 = 128; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE)
pub const NODE_EP_MAX_TOK_VAL: u32 = 129; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE)
pub const NODE_EP_DIAG: u32 = 130;
pub const NODE_INSP_KPI_PROTO: u32 = 131;
pub const NODE_INSP_KPI_MSGS: u32 = 132;
pub const NODE_INSP_KPI_CTX: u32 = 133;
pub const NODE_INSP_KPI_STATUS: u32 = 134;
pub const NODE_INSP_BODY_DOC: u32 = 135;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<chat|endpoints|inspector>",
        summary: "Switch active ModChat workspace tab",
    },
    CommandSpec {
        verb: "provider",
        args: "<llamacpp|openai|gemini|next>",
        summary: "Select active AI provider profile",
    },
    CommandSpec {
        verb: "transport",
        args: "<demo|live|toggle>",
        summary: "Switch Offline Demo or Live HTTP transport",
    },
    CommandSpec {
        verb: "chat.new",
        args: "[title]",
        summary: "Create a new conversation thread",
    },
    CommandSpec {
        verb: "chat.select",
        args: "<idx>",
        summary: "Select conversation thread by 0-based index",
    },
    CommandSpec {
        verb: "chat.delete",
        args: "[idx]",
        summary: "Delete active or indexed conversation thread",
    },
    CommandSpec {
        verb: "chat.clear",
        args: "",
        summary: "Clear messages in active conversation",
    },
    CommandSpec {
        verb: "chat.send",
        args: "<PROMPT>",
        summary: "Send prompt in active conversation",
    },
    CommandSpec {
        verb: "chat.draft",
        args: "<TEXT>",
        summary: "Set message composer draft text",
    },
    CommandSpec {
        verb: "chat.quick",
        args: "<0..2>",
        summary: "Send quick-prompt chip by index",
    },
    CommandSpec {
        verb: "chat.copy",
        args: "",
        summary: "Copy last assistant reply to clipboard",
    },
    CommandSpec {
        verb: "preset",
        args: "<0..3|general|systems|review|brief>",
        summary: "Apply system prompt preset",
    },
    CommandSpec {
        verb: "endpoint.url",
        args: "<URL>",
        summary: "Set active provider endpoint URL",
    },
    CommandSpec {
        verb: "endpoint.model",
        args: "<MODEL>",
        summary: "Set active provider model ID",
    },
    CommandSpec {
        verb: "endpoint.system",
        args: "<TEXT>",
        summary: "Set active thread system prompt",
    },
    CommandSpec {
        verb: "endpoint.api_key",
        args: "api_key=<SECRET>",
        summary: "Set active provider API key (strictly redacted)",
    },
    CommandSpec {
        verb: "endpoint.api_key_clear",
        args: "",
        summary: "Clear active provider API key",
    },
    CommandSpec {
        verb: "endpoint.show_key",
        args: "<on|off|toggle>",
        summary: "Toggle API key on-screen masking",
    },
    CommandSpec {
        verb: "endpoint.tls_insecure",
        args: "<on|off|toggle>",
        summary: "Toggle insecure TLS verify bypass",
    },
    CommandSpec {
        verb: "endpoint.test",
        args: "",
        summary: "Run bounded 5s HTTP/TLS endpoint probe",
    },
    CommandSpec {
        verb: "endpoint.reset",
        args: "",
        summary: "Reset active provider profile defaults",
    },
    CommandSpec {
        verb: "temp",
        args: "<0.0..2.0|+N|-N|inc|dec|min|max>",
        summary: "Set or adjust sampling temperature",
    },
    CommandSpec {
        verb: "max_tokens",
        args: "<128..4096|+N|-N|inc|dec|min|max>",
        summary: "Set or adjust max completion tokens",
    },
    CommandSpec {
        verb: "inspector.sub",
        args: "<request|response|trace>",
        summary: "Select Inspector wire sub-tab",
    },
    CommandSpec {
        verb: "inspector.copy",
        args: "",
        summary: "Copy Inspector wire view to clipboard",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom|page_up|page_down> [target=chat|threads|inspector]",
        summary: "Scroll chat feed, thread list, or inspector",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Persist config and history to appdata",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show ModChat command list in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh active session and log summary",
    },
];

/// Optional host/OS side-effect requested after a pure semantic state mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticSideEffect {
    None,
    PersistConfig,
    PersistHistory,
    PersistAll,
    SendLivePrompt,
    RunEndpointProbe,
    CopyLastReply,
    CopyInspector,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ModChat AI.
pub fn schema_json(state: &AppState, lay: &Layout) -> String {
    let tree = build_semantic_tree(state, lay);
    format_schema_json("modchat", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Returns `true` when an incoming command or argument carries credentials / API key material
/// so `dispatch_semantic_act_logged` / `dispatch_action_logged` unconditionally redacts it.
pub fn is_sensitive_command_text(raw: &str) -> bool {
    let (verb, _) = parse_command_line(raw);
    if verb_eq(verb, "endpoint.api_key")
        || verb_eq(verb, "api_key")
        || verb_eq(verb, "set_api_key")
    {
        return true;
    }
    contains_secret_pattern(raw)
}

/// Build a semantic tree snapshot for `dispatch_action_logged` / `dispatch_semantic_act_logged`,
/// marking the target node `ST_SECRET` if the raw payload contains API key / credential text so
/// that zero plaintext secrets ever enter `SemanticLogger` or OS semantic logs.
pub fn build_semantic_tree_for_dispatch(
    state: &AppState,
    lay: &Layout,
    node_id: u32,
    raw_arg: &str,
) -> SemanticTree {
    let base = build_semantic_tree(state, lay);
    if node_id == NODE_EP_API_KEY || !is_sensitive_command_text(raw_arg) {
        return base;
    }
    let mut masked = SemanticTree::new();
    for n in base.nodes() {
        let states = if n.id == node_id {
            n.states | ST_SECRET
        } else {
            n.states
        };
        masked.push_child(n.id, n.parent_id, n.role, states, n.rect, &n.label, &n.value);
    }
    masked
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

fn tab_name(tab: Tab) -> &'static str {
    match tab {
        Tab::Chat => "chat",
        Tab::Endpoints => "endpoints",
        Tab::Inspector => "inspector",
    }
}

/// Builds the complete OS-native Semantic Control v3 tree matching the painted layout for `state`.
pub fn build_semantic_tree(state: &AppState, lay: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let prof = state.active_profile();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, strictly in-bounds titlebar rect)
    let ctl_summary = format!(
        "{} | {} | {} | tab={} | {} chats",
        state.active_provider.short_name(),
        prof.model,
        if state.transport == TransportMode::LiveHttp {
            "live"
        } else {
            "demo"
        },
        tab_name(state.tab),
        state.conversations.len()
    );
    tree.app_control(
        Rect::from_xywh(0, 0, WIN_W as i32, TOOLBAR_Y),
        "ModChat AI Control",
        &ctl_summary,
    );

    // 1. Top Toolbar: Session readout + Tabs + Provider Switch + Transport Mode
    let session_val = format!(
        "{} | {} | {}",
        state.active_provider.short_name(),
        prof.model,
        if state.transport == TransportMode::LiveHttp {
            "Live HTTP"
        } else {
            "Offline Demo"
        }
    );
    tree.label_val(
        NODE_ACTIVE_SESSION,
        Rect::from_xywh(46, 36, 170, 28),
        "Active Session",
        &session_val,
    );

    tree.tab(
        NODE_TAB_CHAT,
        lay.tabs[0],
        "Chat Tab",
        state.tab == Tab::Chat,
        false,
    );
    tree.tab(
        NODE_TAB_ENDPOINTS,
        lay.tabs[1],
        "Endpoints Tab",
        state.tab == Tab::Endpoints,
        false,
    );
    tree.tab(
        NODE_TAB_INSPECTOR,
        lay.tabs[2],
        "Inspector Tab",
        state.tab == Tab::Inspector,
        false,
    );

    let prov_btn_label = format!("Switch Provider: {}", state.active_provider.short_name());
    tree.button(
        NODE_PROVIDER_CYCLE,
        lay.quick_provider,
        &prov_btn_label,
        true,
        false,
    );
    tree.checkbox(
        NODE_TRANSPORT_TOGGLE,
        lay.transport_toggle,
        "Live HTTP Mode",
        state.transport == TransportMode::LiveHttp,
        true,
    );

    // 2. Sidebar: Conversation pager, New Chat, ScrollArea + Visible Threads, Active Delete, Presets
    let (start, end) = state.visible_thread_range();
    let has_prev = start > 0;
    let has_next = end < state.conversations.len();

    tree.button(
        NODE_THREAD_PREV,
        lay.thread_prev,
        "Previous Chats Page",
        has_prev,
        false,
    );
    tree.button(
        NODE_THREAD_NEXT,
        lay.thread_next,
        "Next Chats Page",
        has_next,
        false,
    );
    tree.button(NODE_NEW_CHAT, lay.new_chat, "New Chat", true, false);

    let threads_summary = format!(
        "{}-{} of {} chats",
        start + 1,
        end.max(start + 1),
        state.conversations.len()
    );
    tree.scrollarea(
        NODE_THREAD_SCROLL,
        lay.thread_list_box,
        "Conversation List",
        &threads_summary,
    );

    let active_vis = state.active_visible_row();
    for vis_i in 0..(end - start).min(MAX_VISIBLE_THREADS) {
        let abs_i = start + vis_i;
        let conv = &state.conversations[abs_i];
        let label = format!("Chat {}: {}", abs_i + 1, truncate_ellipsis(&conv.title, 28));
        let val = format!(
            "{} | {} msg | ~{} tok",
            conv.provider.short_name(),
            conv.messages.len(),
            conv.estimated_tokens()
        );
        tree.list_item_in(
            NODE_THREAD_ROW_BASE + vis_i as u32,
            NODE_THREAD_SCROLL,
            lay.thread_rows[vis_i],
            &label,
            &val,
            abs_i == state.active_conv,
        );
        if active_vis == Some(vis_i) {
            let del_label = if state.conversations.len() > 1 {
                "Delete Active Chat"
            } else {
                "Clear Active Chat"
            };
            tree.button(
                NODE_THREAD_DELETE_ACTIVE,
                lay.thread_deletes[vis_i],
                del_label,
                true,
                false,
            );
        }
    }

    let active_preset = state.current_conv().preset_idx;
    for (i, preset) in SYSTEM_PRESETS.iter().enumerate() {
        let label = format!("Preset: {}", preset.name);
        tree.list_item(
            NODE_PRESET_BASE + i as u32,
            lay.preset_btns[i],
            &label,
            preset.badge,
            i == active_preset,
        );
    }

    // 3. Active Tab Content
    match state.tab {
        Tab::Chat => build_chat_nodes(state, lay, &mut tree),
        Tab::Endpoints => build_endpoints_nodes(state, lay, &mut tree),
        Tab::Inspector => build_inspector_nodes(state, lay, &mut tree),
    }

    // 4. Status Bar Readout (mirrored for LLM inspection)
    tree.label_val(NODE_STATUS_BAR, lay.status_bar, "Status", &state.status_text);

    tree
}

fn build_chat_nodes(state: &AppState, lay: &Layout, tree: &mut SemanticTree) {
    let conv = state.current_conv();
    let prof = state.active_profile();

    let header_val = format!(
        "{} ({} msgs, ~{} tok)",
        conv.title,
        conv.messages.len(),
        conv.estimated_tokens()
    );
    tree.label_val(
        NODE_CHAT_HEADER,
        Rect::from_xywh(MAIN_LEFT + 10, lay.chat_header.top + 2, 188, 30),
        "Active Thread",
        &header_val,
    );
    tree.label_val(
        NODE_CHAT_MODEL_BADGE,
        Rect::from_xywh(412, lay.chat_header.top + 6, 166, 22),
        "Active Model",
        &prof.model,
    );

    let has_reply = conv.last_assistant_reply().is_some();
    tree.button(
        NODE_COPY_LAST,
        lay.copy_last,
        "Copy Last Reply",
        has_reply,
        false,
    );
    tree.button(
        NODE_CLEAR_CHAT,
        lay.clear_chat,
        "Clear Chat",
        !conv.messages.is_empty(),
        false,
    );
    tree.button(NODE_SAVE_NOW, lay.save_now, "Save", true, false);

    // Feed summary document + readable latest user & assistant messages
    let feed_summary = match conv.messages.last() {
        Some(m) => format!("[{}] {}", m.role.as_str(), m.content),
        None => String::from("Empty conversation. Draft a prompt or invoke a Quick Prompt chip."),
    };
    tree.document(
        NODE_CHAT_FEED_DOC,
        lay.chat_feed,
        "Conversation Feed",
        &feed_summary,
        false,
    );

    let last_user = conv
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::User)
        .map(|m| m.content.as_str())
        .unwrap_or("(no user prompt yet)");
    tree.label_val(
        NODE_CHAT_LAST_USER,
        Rect::from_xywh(
            lay.chat_feed.left + 8,
            lay.chat_feed.top + 8,
            lay.chat_feed.width() - 28,
            22,
        ),
        "Last User Prompt",
        last_user,
    );

    let last_reply = conv
        .messages
        .iter()
        .rev()
        .find(|m| m.role == Role::Assistant || m.role == Role::Error)
        .map(|m| m.content.as_str())
        .unwrap_or("(no assistant reply yet)");
    tree.label_val(
        NODE_CHAT_LAST_REPLY,
        Rect::from_xywh(
            lay.chat_feed.left + 8,
            lay.chat_feed.top + 34,
            lay.chat_feed.width() - 28,
            24,
        ),
        "Last Assistant Reply",
        last_reply,
    );

    tree.button(
        NODE_CHAT_SCROLL_UP,
        lay.chat_scroll_up,
        "Scroll Chat Up",
        state.chat_scroll_px > 0,
        false,
    );
    tree.button(
        NODE_CHAT_SCROLL_DOWN,
        lay.chat_scroll_down,
        "Scroll Chat Down",
        state.chat_scroll_px < state.chat_scroll_max,
        false,
    );

    for (i, (label, _)) in QUICK_PROMPTS.iter().enumerate() {
        let chip_label = format!("Quick Prompt: {label}");
        tree.button(
            NODE_QUICK_CHIP_BASE + i as u32,
            lay.quick_chips[i],
            &chip_label,
            true,
            false,
        );
    }

    tree.textbox(
        NODE_COMPOSER,
        lay.composer,
        "Message Composer",
        &state.composer,
        state.composer_focused && !state.sidebar_focused,
    );
    tree.button(NODE_SEND_BTN, lay.send_btn, "Send Message", true, false);

    let est_comp = estimate_tokens(&state.composer);
    let tok_label = if est_comp > 0 {
        format!("~{est_comp} draft tok (~{} ctx)", conv.estimated_tokens())
    } else {
        format!("~{} ctx tok", conv.estimated_tokens())
    };
    tree.label_val(
        NODE_CHAT_TOKEN_BUDGET,
        lay.token_pill,
        "Token Estimate",
        &tok_label,
    );
}

fn build_endpoints_nodes(state: &AppState, lay: &Layout, tree: &mut SemanticTree) {
    let prof = state.active_profile();

    for (i, prov) in ProviderKind::ALL.iter().enumerate() {
        let label = format!("Provider: {}", prov.title());
        let val = format!("{} ({})", prov.protocol_badge(), state.profiles[i].model);
        tree.list_item(
            NODE_PROVIDER_CARD_BASE + i as u32,
            lay.provider_cards[i],
            &label,
            &val,
            state.active_provider == *prov,
        );
    }

    let is_demo = state.transport == TransportMode::OfflineDemo;
    tree.button(
        NODE_MODE_OFFLINE,
        lay.mode_offline,
        "Offline Demo Mode",
        true,
        is_demo,
    );
    tree.button(
        NODE_MODE_LIVE,
        lay.mode_live,
        "Live HTTP Mode (5s)",
        true,
        !is_demo,
    );
    tree.checkbox(
        NODE_INSECURE_TLS,
        lay.insecure_tls,
        "Insecure TLS Bypass",
        prof.insecure_tls,
        true,
    );

    tree.textbox(
        NODE_EP_URL,
        lay.ep_url,
        "Endpoint URL",
        &prof.url,
        state.active_ep_field == Some(EndpointField::Url),
    );
    tree.textbox(
        NODE_EP_MODEL,
        lay.ep_model,
        "Model ID",
        &prof.model,
        state.active_ep_field == Some(EndpointField::Model),
    );
    // Security invariant: ALWAYS Role::Password with ST_SECRET and empty value!
    tree.password(
        NODE_EP_API_KEY,
        lay.ep_key,
        "API Key",
        state.active_ep_field == Some(EndpointField::ApiKey),
    );
    tree.checkbox(
        NODE_TOGGLE_SHOW_KEY,
        lay.toggle_show_key,
        "Show API Key",
        state.show_api_key,
        true,
    );
    tree.textbox(
        NODE_EP_SYSTEM,
        lay.ep_system,
        "System Prompt",
        &state.current_conv().system_prompt,
        state.active_ep_field == Some(EndpointField::SystemPrompt),
    );

    tree.button(
        NODE_TEMP_DEC,
        lay.temp_dec,
        "Decrease Temperature",
        state.temp_tenths > 0,
        false,
    );
    let temp_val = format!("{}.{}", state.temp_tenths / 10, state.temp_tenths % 10);
    tree.slider(NODE_EP_TEMP_VAL, lay.temp_val, "Temperature", &temp_val, true, false);
    tree.button(
        NODE_TEMP_INC,
        lay.temp_inc,
        "Increase Temperature",
        state.temp_tenths < 20,
        false,
    );

    tree.button(
        NODE_MAX_TOK_DEC,
        lay.max_tok_dec,
        "Decrease Max Tokens",
        state.max_tokens > MAX_TOKENS_STEPS[0],
        false,
    );
    let tok_val = format!("{}", state.max_tokens);
    tree.slider(
        NODE_EP_MAX_TOK_VAL,
        lay.max_tok_val,
        "Max Tokens",
        &tok_val,
        true,
        false,
    );
    tree.button(
        NODE_MAX_TOK_INC,
        lay.max_tok_inc,
        "Increase Max Tokens",
        state.max_tokens < MAX_TOKENS_STEPS[MAX_TOKENS_STEPS.len() - 1],
        false,
    );

    tree.button(
        NODE_TEST_ENDPOINT,
        lay.test_endpoint,
        "Test Endpoint (5s)",
        true,
        false,
    );
    tree.button(
        NODE_SAVE_CONFIG,
        lay.save_config,
        "Save Config",
        true,
        false,
    );
    tree.button(
        NODE_RESET_PROVIDER,
        lay.reset_provider,
        "Reset Provider Defaults",
        true,
        false,
    );
    tree.button(
        NODE_JUMP_INSPECTOR,
        lay.jump_inspector,
        "View Wire in Inspector",
        true,
        false,
    );

    let diag_val = format!("POST {} | {}", prof.resolved_url(), state.last_probe_diag);
    tree.panel(NODE_EP_DIAG, lay.diag_card, "Endpoint Diagnostics", &diag_val);
}

fn build_inspector_nodes(state: &AppState, lay: &Layout, tree: &mut SemanticTree) {
    let conv = state.current_conv();

    tree.tab(
        NODE_INSP_SUB_REQUEST,
        lay.insp_sub_tabs[0],
        "Request JSON",
        state.inspector_sub == InspectorSubTab::Request,
        false,
    );
    tree.tab(
        NODE_INSP_SUB_RESPONSE,
        lay.insp_sub_tabs[1],
        "Last Response",
        state.inspector_sub == InspectorSubTab::Response,
        false,
    );
    tree.tab(
        NODE_INSP_SUB_TRACE,
        lay.insp_sub_tabs[2],
        "HTTP Trace",
        state.inspector_sub == InspectorSubTab::Trace,
        false,
    );
    tree.button(
        NODE_COPY_INSPECTOR,
        lay.copy_inspector,
        "Copy Inspector Output",
        true,
        false,
    );

    tree.label_val(
        NODE_INSP_KPI_PROTO,
        lay.kpi_cards[0],
        "Protocol",
        state.active_provider.protocol_badge(),
    );
    let turns_str = format!("{} turns", conv.messages.len());
    tree.label_val(NODE_INSP_KPI_MSGS, lay.kpi_cards[1], "Messages", &turns_str);
    let ctx_str = format!("~{} tok", conv.estimated_tokens());
    tree.label_val(
        NODE_INSP_KPI_CTX,
        lay.kpi_cards[2],
        "Estimated Context",
        &ctx_str,
    );
    let status_val = match state.last_rtt_ms {
        Some(ms) => format!("{} ({ms}ms)", state.last_http_status),
        None => state.last_http_status.clone(),
    };
    tree.label_val(
        NODE_INSP_KPI_STATUS,
        lay.kpi_cards[3],
        "Last HTTP Status",
        &status_val,
    );

    // Inspector wire view preview (already redacts API keys via mask_key=true)
    let full_text = state.build_inspector_text();
    let mut preview = String::new();
    for line in full_text.lines().skip(state.inspector_scroll_lines).take(4) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !preview.is_empty() {
            preview.push(' ');
        }
        preview.push_str(trimmed);
        if preview.len() >= 96 {
            break;
        }
    }
    tree.document(
        NODE_INSP_BODY_DOC,
        lay.insp_body,
        "Inspector Wire View",
        &preview,
        false,
    );

    tree.button(
        NODE_INSP_SCROLL_UP,
        lay.insp_scroll_up,
        "Scroll Inspector Up",
        state.inspector_scroll_lines > 0,
        false,
    );
    tree.button(
        NODE_INSP_SCROLL_DOWN,
        lay.insp_scroll_down,
        "Scroll Inspector Down",
        true,
        false,
    );
}

// ---------------------------------------------------------------------------
// Parsing helpers (zero-float, no_std)
// ---------------------------------------------------------------------------

fn parse_temp_arg(arg: &str, current_tenths: u8) -> Option<u8> {
    let s = arg.trim();
    if s.is_empty() {
        return None;
    }
    let dec_candidate = s.strip_prefix('=').map(|r| r.trim()).unwrap_or(s);
    if let Some((whole_s, frac_s)) = dec_candidate.split_once('.') {
        if whole_s.is_empty() || frac_s.is_empty() {
            return None;
        }
        if !whole_s.bytes().all(|b| b.is_ascii_digit())
            || !frac_s.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let whole = whole_s.parse::<u32>().ok()?;
        let first_frac = (frac_s.as_bytes()[0] - b'0') as u32;
        let tenths = whole.saturating_mul(10).saturating_add(first_frac).min(20);
        return Some(tenths as u8);
    }
    parse_adjust_delta(s, current_tenths as i32, 1, 0, 20).map(|v| v as u8)
}

fn parse_max_tokens_arg(arg: &str, current: u32) -> Option<u32> {
    let s = arg.trim();
    if s.is_empty() {
        return None;
    }
    if s.eq_ignore_ascii_case("inc") {
        let pos = MAX_TOKENS_STEPS
            .iter()
            .position(|&v| v >= current)
            .unwrap_or(3);
        let next = (pos + 1).min(MAX_TOKENS_STEPS.len() - 1);
        return Some(MAX_TOKENS_STEPS[next]);
    }
    if s.eq_ignore_ascii_case("dec") {
        let pos = MAX_TOKENS_STEPS
            .iter()
            .position(|&v| v >= current)
            .unwrap_or(3);
        let next = pos.saturating_sub(1);
        return Some(MAX_TOKENS_STEPS[next]);
    }
    parse_adjust_delta(
        s,
        current as i32,
        128,
        MAX_TOKENS_STEPS[0] as i32,
        MAX_TOKENS_STEPS[MAX_TOKENS_STEPS.len() - 1] as i32,
    )
    .map(|v| v as u32)
}

fn parse_on_off_toggle(arg: &str, current: bool) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("toggle") {
        Some(!current)
    } else if s.eq_ignore_ascii_case("on")
        || s.eq_ignore_ascii_case("true")
        || s == "1"
    {
        Some(true)
    } else if s.eq_ignore_ascii_case("off")
        || s.eq_ignore_ascii_case("false")
        || s == "0"
    {
        Some(false)
    } else {
        None
    }
}

fn apply_chat_scroll(state: &mut AppState, dir: &str) -> bool {
    let s = dir.trim();
    if s.is_empty() {
        return false;
    }
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("dec") {
        state.chat_stick_bottom = false;
        state.chat_scroll_px = (state.chat_scroll_px - 64).max(0);
        return true;
    }
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("inc") {
        state.chat_scroll_px = (state.chat_scroll_px + 64).min(state.chat_scroll_max);
        if state.chat_scroll_px >= state.chat_scroll_max {
            state.chat_stick_bottom = true;
        }
        return true;
    }
    if s.eq_ignore_ascii_case("page_up") || s.eq_ignore_ascii_case("pgup") {
        state.chat_stick_bottom = false;
        state.chat_scroll_px = (state.chat_scroll_px - 180).max(0);
        return true;
    }
    if s.eq_ignore_ascii_case("page_down") || s.eq_ignore_ascii_case("pgdn") {
        state.chat_scroll_px = (state.chat_scroll_px + 180).min(state.chat_scroll_max);
        if state.chat_scroll_px >= state.chat_scroll_max {
            state.chat_stick_bottom = true;
        }
        return true;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") || s.eq_ignore_ascii_case("min") {
        state.chat_stick_bottom = false;
        state.chat_scroll_px = 0;
        return true;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") || s.eq_ignore_ascii_case("max") {
        state.chat_scroll_px = state.chat_scroll_max;
        state.chat_stick_bottom = true;
        return true;
    }
    if let Some(next) = parse_adjust_delta(s, state.chat_scroll_px, 64, 0, state.chat_scroll_max) {
        state.chat_scroll_px = next;
        state.chat_stick_bottom = next >= state.chat_scroll_max;
        return true;
    }
    false
}

fn apply_thread_scroll(state: &mut AppState, dir: &str) -> bool {
    let s = dir.trim();
    if s.is_empty() {
        return false;
    }
    let max_off = state.conversations.len().saturating_sub(MAX_VISIBLE_THREADS);
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("dec") || s.eq_ignore_ascii_case("page_up") {
        state.page_threads(false);
        return true;
    }
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("inc") || s.eq_ignore_ascii_case("page_down") {
        state.page_threads(true);
        return true;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") || s.eq_ignore_ascii_case("min") {
        state.thread_page_offset = 0;
        return true;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") || s.eq_ignore_ascii_case("max") {
        state.thread_page_offset = max_off;
        return true;
    }
    if let Some(next) = parse_adjust_delta(s, state.thread_page_offset as i32, 1, 0, max_off as i32) {
        state.thread_page_offset = next as usize;
        return true;
    }
    false
}

fn apply_inspector_scroll(state: &mut AppState, dir: &str) -> bool {
    let s = dir.trim();
    if s.is_empty() {
        return false;
    }
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("dec") {
        state.inspector_scroll_lines = state.inspector_scroll_lines.saturating_sub(4);
        return true;
    }
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("inc") {
        state.inspector_scroll_lines = state.inspector_scroll_lines.saturating_add(4);
        return true;
    }
    if s.eq_ignore_ascii_case("page_up") || s.eq_ignore_ascii_case("pgup") {
        state.inspector_scroll_lines = state.inspector_scroll_lines.saturating_sub(12);
        return true;
    }
    if s.eq_ignore_ascii_case("page_down") || s.eq_ignore_ascii_case("pgdn") {
        state.inspector_scroll_lines = state.inspector_scroll_lines.saturating_add(12);
        return true;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") || s.eq_ignore_ascii_case("min") {
        state.inspector_scroll_lines = 0;
        return true;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") || s.eq_ignore_ascii_case("max") {
        let total = state.build_inspector_text().lines().count();
        state.inspector_scroll_lines = total.saturating_sub(4);
        return true;
    }
    if let Some(next) = parse_adjust_delta(s, state.inspector_scroll_lines as i32, 4, 0, 4096) {
        state.inspector_scroll_lines = next as usize;
        return true;
    }
    false
}

/// Pure host-testable semantic action handler (convenience wrapper discarding side effects).
#[allow(dead_code)]
pub fn handle_semantic_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(state, node_id, action).0
}

fn handle_app_command(state: &mut AppState, raw: &str) -> (SemanticOutcome, SemanticSideEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    if verb_eq(verb, "tab") {
        let target = match args.trim().to_ascii_lowercase().as_str() {
            "chat" => Some(Tab::Chat),
            "endpoints" | "endpoint" | "config" => Some(Tab::Endpoints),
            "inspector" | "wire" | "trace" => Some(Tab::Inspector),
            _ => None,
        };
        return match target {
            Some(t) => {
                state.switch_tab(t);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            None => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    if verb_eq(verb, "provider") {
        let prov = match args.trim().to_ascii_lowercase().as_str() {
            "llamacpp" | "llama" | "llama.cpp" | "0" => Some(ProviderKind::LlamaCpp),
            "openai" | "1" => Some(ProviderKind::OpenAi),
            "gemini" | "google" | "2" => Some(ProviderKind::Gemini),
            "next" | "cycle" => Some(state.active_provider.next()),
            _ => None,
        };
        return match prov {
            Some(p) => {
                state.set_provider(p);
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            None => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    if verb_eq(verb, "transport") {
        let mode = match args.trim().to_ascii_lowercase().as_str() {
            "demo" | "offline" => Some(TransportMode::OfflineDemo),
            "live" | "http" | "https" => Some(TransportMode::LiveHttp),
            "" | "toggle" => Some(match state.transport {
                TransportMode::OfflineDemo => TransportMode::LiveHttp,
                TransportMode::LiveHttp => TransportMode::OfflineDemo,
            }),
            _ => None,
        };
        return match mode {
            Some(m) => {
                if state.transport != m {
                    state.toggle_transport();
                } else {
                    state.set_status(format!("Transport mode: {}", m.as_str()), false);
                }
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            None => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    if verb_eq(verb, "chat.new") {
        state.new_conversation();
        let custom_title = parse_kv_arg(args, "title").unwrap_or(args).trim();
        if !custom_title.is_empty() {
            state.current_conv_mut().title = String::from(custom_title);
        }
        return (SemanticOutcome::Ok, SemanticSideEffect::PersistHistory);
    }

    if verb_eq(verb, "chat.select") {
        let raw_idx = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = raw_idx.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        if idx >= state.conversations.len() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.select_conversation(idx);
        state.tab = Tab::Chat;
        state.composer_focused = true;
        state.sidebar_focused = false;
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "chat.delete") {
        let raw_idx = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let idx = if raw_idx.is_empty() {
            state.active_conv
        } else {
            match raw_idx.parse::<usize>() {
                Ok(i) if i < state.conversations.len() => i,
                _ => return (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        };
        state.delete_conversation(idx);
        return (SemanticOutcome::Ok, SemanticSideEffect::PersistHistory);
    }

    if verb_eq(verb, "chat.clear") {
        state.clear_current_messages();
        return (SemanticOutcome::Ok, SemanticSideEffect::PersistHistory);
    }

    if verb_eq(verb, "chat.send") {
        let prompt = parse_kv_arg(args, "prompt").unwrap_or(args).trim();
        if prompt.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        return dispatch_prompt_submission(state, prompt);
    }

    if verb_eq(verb, "chat.draft") {
        let text = parse_kv_arg(args, "text").unwrap_or(args);
        state.set_composer_text(text);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "chat.quick") {
        let raw_idx = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        let Ok(idx) = raw_idx.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        let Some((_, prompt)) = QUICK_PROMPTS.get(idx) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        return dispatch_prompt_submission(state, prompt);
    }

    if verb_eq(verb, "chat.copy") {
        return if state.current_conv().last_assistant_reply().is_some() {
            state.set_status(String::from("Copied last assistant reply"), false);
            (SemanticOutcome::Ok, SemanticSideEffect::CopyLastReply)
        } else {
            state.set_status(String::from("No assistant reply in current thread"), false);
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        };
    }

    if verb_eq(verb, "preset") {
        let sel = args.trim().to_ascii_lowercase();
        let idx = match sel.as_str() {
            "0" | "general" => Some(0),
            "1" | "systems" | "rust" => Some(1),
            "2" | "review" => Some(2),
            "3" | "brief" | "concise" => Some(3),
            _ => None,
        };
        return match idx {
            Some(i) => {
                state.apply_preset(i);
                (SemanticOutcome::Ok, SemanticSideEffect::PersistHistory)
            }
            None => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    if verb_eq(verb, "endpoint.url") {
        let url = parse_kv_arg(args, "url").unwrap_or(args).trim();
        if url.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.set_endpoint_field_text(EndpointField::Url, url);
        return (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig);
    }

    if verb_eq(verb, "endpoint.model") {
        let model = parse_kv_arg(args, "model").unwrap_or(args).trim();
        if model.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.set_endpoint_field_text(EndpointField::Model, model);
        return (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig);
    }

    if verb_eq(verb, "endpoint.system") {
        let sys = parse_kv_arg(args, "text").unwrap_or(args).trim();
        if sys.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.set_endpoint_field_text(EndpointField::SystemPrompt, sys);
        return (SemanticOutcome::Ok, SemanticSideEffect::PersistHistory);
    }

    if verb_eq(verb, "endpoint.api_key") {
        let secret = parse_kv_arg(args, "api_key")
            .or_else(|| parse_kv_arg(args, "key"))
            .unwrap_or(args)
            .trim();
        if secret.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.set_endpoint_field_text(EndpointField::ApiKey, secret);
        state
            .sem_log
            .log_secret(0, LogActor::Agent, NODE_EP_API_KEY, "endpoint.api_key", "API Key");
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "endpoint.api_key_clear") {
        state.set_endpoint_field_text(EndpointField::ApiKey, "");
        state.set_status(String::from("Cleared API Key"), false);
        state
            .sem_log
            .log_secret(0, LogActor::Agent, NODE_EP_API_KEY, "endpoint.api_key_clear", "API Key");
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "endpoint.show_key") {
        let Some(next) = parse_on_off_toggle(args, state.show_api_key) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.show_api_key = next;
        state.set_status(
            String::from(if next {
                "API Key visibility: shown on screen (still redacted in Semantic UI)"
            } else {
                "API Key visibility: masked"
            }),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "endpoint.tls_insecure") {
        let cur = state.active_profile().insecure_tls;
        let Some(next) = parse_on_off_toggle(args, cur) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.active_profile_mut().insecure_tls = next;
        state.set_status(
            format!(
                "Insecure TLS verify bypass: {}",
                if next { "ON" } else { "OFF" }
            ),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig);
    }

    if verb_eq(verb, "endpoint.test") {
        let probe_url = state.active_profile().probe_url();
        state.set_status(format!("Probing {probe_url} (5s timeout)..."), false);
        state.last_probe_diag = format!("Testing {probe_url}...");
        return (SemanticOutcome::Ok, SemanticSideEffect::RunEndpointProbe);
    }

    if verb_eq(verb, "endpoint.reset") {
        state.reset_active_provider();
        return (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig);
    }

    if verb_eq(verb, "temp") || verb_eq(verb, "temperature") {
        let Some(next) = parse_temp_arg(args, state.temp_tenths) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.set_temperature_tenths(next);
        return (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig);
    }

    if verb_eq(verb, "max_tokens") {
        let Some(next) = parse_max_tokens_arg(args, state.max_tokens) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.set_max_tokens_value(next);
        return (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig);
    }

    if verb_eq(verb, "inspector.sub") {
        let sub = match args.trim().to_ascii_lowercase().as_str() {
            "request" | "req" => Some(InspectorSubTab::Request),
            "response" | "resp" => Some(InspectorSubTab::Response),
            "trace" => Some(InspectorSubTab::Trace),
            _ => None,
        };
        return match sub {
            Some(s) => {
                state.tab = Tab::Inspector;
                state.select_inspector_sub(s);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            None => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    if verb_eq(verb, "inspector.copy") {
        state.set_status(String::from("Copied inspector wire view"), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::CopyInspector);
    }

    if verb_eq(verb, "scroll") {
        let target = parse_kv_arg(args, "target").unwrap_or("");
        let (dir_tok, _) = parse_command_line(args);
        let dir = parse_kv_arg(args, "dir").unwrap_or(dir_tok);
        let ok = if target.eq_ignore_ascii_case("threads") || target.eq_ignore_ascii_case("chats") {
            apply_thread_scroll(state, dir)
        } else if target.eq_ignore_ascii_case("inspector") {
            apply_inspector_scroll(state, dir)
        } else if target.eq_ignore_ascii_case("chat") {
            apply_chat_scroll(state, dir)
        } else {
            match state.tab {
                Tab::Chat if state.sidebar_focused => apply_thread_scroll(state, dir),
                Tab::Chat => apply_chat_scroll(state, dir),
                Tab::Inspector => apply_inspector_scroll(state, dir),
                Tab::Endpoints => apply_thread_scroll(state, dir),
            }
        };
        return if ok {
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticSideEffect::None)
        };
    }

    if verb_eq(verb, "save") {
        state.set_status(
            String::from("Saved config & conversations to /home/.appdata/modchat"),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::PersistAll);
    }

    if verb_eq(verb, "help") {
        state.set_status(
            format!(
                "Commands ({}): tab, provider, transport, chat.new/select/delete/clear/send/draft/quick/copy, preset, endpoint.*, temp, max_tokens, inspector.*, scroll, save, schema, status",
                COMMANDS.len()
            ),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "schema") {
        let lay = Layout::compute();
        let js = schema_json(state, &lay);
        let tree = build_semantic_tree(state, &lay);
        state.set_status(
            format!(
                "Schema v3: {} cmds, {} nodes, {} B",
                COMMANDS.len(),
                tree.len(),
                js.len()
            ),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "status") {
        let conv = state.current_conv();
        let prof = state.active_profile();
        let log_sum = state.sem_log.summary_text();
        let summary = if log_sum.is_empty() {
            format!(
                "{} ({}) | {} | tab={} | {} msgs (~{} tok)",
                state.active_provider.short_name(),
                prof.model,
                state.transport.as_str(),
                tab_name(state.tab),
                conv.messages.len(),
                conv.estimated_tokens()
            )
        } else {
            format!(
                "{} ({}) | {} | {} msgs | log: {}",
                state.active_provider.short_name(),
                prof.model,
                state.transport.as_str(),
                conv.messages.len(),
                log_sum
            )
        };
        state.set_status(summary, false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
}

/// Dispatches an incoming `OP_SEMANTIC_ACT` against `AppState`, returning both the
/// protocol outcome and any OS-level side effect (persistence, live HTTP, clipboard).
pub fn handle_semantic_act_with_effect(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                handle_app_command(state, cmd)
            }
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                handle_app_command(state, "status")
            }
            SemanticAction::Toggle => {
                state.toggle_transport();
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            SemanticAction::Scroll(dir) => handle_app_command(state, &format!("scroll {dir}")),
            SemanticAction::Adjust(delta) => {
                if state.tab == Tab::Endpoints {
                    handle_app_command(state, &format!("temp {delta}"))
                } else {
                    handle_app_command(state, &format!("scroll {delta}"))
                }
            }
        };
    }

    // 1. Always-visible Toolbar & Sidebar nodes
    match node_id {
        NODE_TAB_CHAT => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.switch_tab(Tab::Chat);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_TAB_ENDPOINTS => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.switch_tab(Tab::Endpoints);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_TAB_INSPECTOR => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.switch_tab(Tab::Inspector);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_PROVIDER_CYCLE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let next = state.active_provider.next();
                    state.set_provider(next);
                    (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_TRANSPORT_TOGGLE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.toggle_transport();
                    (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_NEW_CHAT => {
            return match action {
                SemanticAction::Invoke => {
                    state.new_conversation();
                    (SemanticOutcome::Ok, SemanticSideEffect::PersistHistory)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_THREAD_PREV => {
            return match action {
                SemanticAction::Invoke => {
                    state.page_threads(false);
                    state.set_status(String::from("Paged conversation list up"), false);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_THREAD_NEXT => {
            return match action {
                SemanticAction::Invoke => {
                    state.page_threads(true);
                    state.set_status(String::from("Paged conversation list down"), false);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_THREAD_SCROLL => {
            return match action {
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    if apply_thread_scroll(state, dir) {
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                    }
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.sidebar_focused = true;
                    state.composer_focused = false;
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_THREAD_DELETE_ACTIVE => {
            let Some(vis_i) = state.active_visible_row() else {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            };
            return match action {
                SemanticAction::Invoke => {
                    let (start, _) = state.visible_thread_range();
                    state.delete_conversation(start + vis_i);
                    (SemanticOutcome::Ok, SemanticSideEffect::PersistHistory)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        id if (NODE_THREAD_ROW_BASE..NODE_THREAD_ROW_BASE + MAX_VISIBLE_THREADS as u32)
            .contains(&id) =>
        {
            let vis_i = (id - NODE_THREAD_ROW_BASE) as usize;
            let (start, end) = state.visible_thread_range();
            if start + vis_i >= end {
                return (SemanticOutcome::NotFound, SemanticSideEffect::None);
            }
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.select_conversation(start + vis_i);
                    state.tab = Tab::Chat;
                    state.composer_focused = true;
                    state.sidebar_focused = false;
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Scroll(dir) => {
                    if apply_thread_scroll(state, dir) {
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        id if (NODE_PRESET_BASE..NODE_PRESET_BASE + SYSTEM_PRESETS.len() as u32).contains(&id) => {
            let idx = (id - NODE_PRESET_BASE) as usize;
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.apply_preset(idx);
                    (SemanticOutcome::Ok, SemanticSideEffect::PersistHistory)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_STATUS_BAR | NODE_ACTIVE_SESSION => {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        _ => {}
    }

    // 2. Tab-specific nodes
    match state.tab {
        Tab::Chat => handle_chat_act(state, node_id, action),
        Tab::Endpoints => handle_endpoints_act(state, node_id, action),
        Tab::Inspector => handle_inspector_act(state, node_id, action),
    }
}

fn dispatch_prompt_submission(
    state: &mut AppState,
    raw_prompt: &str,
) -> (SemanticOutcome, SemanticSideEffect) {
    let Some(prompt) = state.push_user_prompt(raw_prompt) else {
        state.set_status(
            String::from("Type a message or click a quick-prompt chip below the feed"),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    };
    state.tab = Tab::Chat;
    state.composer_focused = true;
    state.sidebar_focused = false;
    match state.transport {
        TransportMode::OfflineDemo => {
            state.finish_demo_reply(&prompt);
            (SemanticOutcome::Ok, SemanticSideEffect::PersistHistory)
        }
        TransportMode::LiveHttp => {
            let prov_name = state.active_provider.title();
            state.set_status(
                format!("Sending request to {prov_name} (5s timeout)..."),
                false,
            );
            (SemanticOutcome::Ok, SemanticSideEffect::SendLivePrompt)
        }
    }
}

fn handle_chat_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    match node_id {
        NODE_COPY_LAST => match action {
            SemanticAction::Invoke => {
                if state.current_conv().last_assistant_reply().is_some() {
                    state.set_status(String::from("Copied last assistant reply"), false);
                    (SemanticOutcome::Ok, SemanticSideEffect::CopyLastReply)
                } else {
                    state.set_status(
                        String::from("No assistant reply in current thread"),
                        false,
                    );
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_CLEAR_CHAT => match action {
            SemanticAction::Invoke => {
                state.clear_current_messages();
                (SemanticOutcome::Ok, SemanticSideEffect::PersistHistory)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_SAVE_NOW => match action {
            SemanticAction::Invoke => {
                state.set_status(
                    String::from("Saved config & conversations to /home/.appdata/modchat"),
                    false,
                );
                (SemanticOutcome::Ok, SemanticSideEffect::PersistAll)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_CHAT_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                state.chat_stick_bottom = false;
                state.chat_scroll_px = (state.chat_scroll_px - 64).max(0);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_CHAT_SCROLL_DOWN => match action {
            SemanticAction::Invoke => {
                state.chat_scroll_px = (state.chat_scroll_px + 64).min(state.chat_scroll_max);
                if state.chat_scroll_px >= state.chat_scroll_max {
                    state.chat_stick_bottom = true;
                }
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_CHAT_FEED_DOC => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.composer_focused = true;
                state.sidebar_focused = false;
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if apply_chat_scroll(state, dir) {
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        id if (NODE_QUICK_CHIP_BASE..NODE_QUICK_CHIP_BASE + QUICK_PROMPTS.len() as u32)
            .contains(&id) =>
        {
            let idx = (id - NODE_QUICK_CHIP_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let prompt = QUICK_PROMPTS[idx].1;
                    dispatch_prompt_submission(state, prompt)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NODE_COMPOSER => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.composer_focused = true;
                state.sidebar_focused = false;
                state.composer_cursor = state.composer.chars().count();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(text) => {
                state.set_composer_text(text);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_SEND_BTN => match action {
            SemanticAction::Invoke => {
                let text = core::mem::take(&mut state.composer);
                state.composer_cursor = 0;
                dispatch_prompt_submission(state, &text)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_CHAT_HEADER
        | NODE_CHAT_MODEL_BADGE
        | NODE_CHAT_TOKEN_BUDGET
        | NODE_CHAT_LAST_REPLY
        | NODE_CHAT_LAST_USER => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}

fn handle_endpoints_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    match node_id {
        id if (NODE_PROVIDER_CARD_BASE..NODE_PROVIDER_CARD_BASE + 3).contains(&id) => {
            let idx = (id - NODE_PROVIDER_CARD_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.set_provider(ProviderKind::from_index(idx));
                    (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NODE_MODE_OFFLINE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.transport = TransportMode::OfflineDemo;
                state.set_status(String::from("Switched to Offline Demo mode"), false);
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_MODE_LIVE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.transport = TransportMode::LiveHttp;
                state.set_status(
                    String::from("Switched to Live HTTP/HTTPS mode (5s timeout)"),
                    false,
                );
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INSECURE_TLS => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                let cur = state.active_profile().insecure_tls;
                state.active_profile_mut().insecure_tls = !cur;
                state.set_status(
                    format!(
                        "Insecure TLS verify bypass: {}",
                        if !cur { "ON" } else { "OFF" }
                    ),
                    false,
                );
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_EP_URL => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus_endpoint_field(EndpointField::Url);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(text) => {
                state.set_endpoint_field_text(EndpointField::Url, text);
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_EP_MODEL => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus_endpoint_field(EndpointField::Model);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(text) => {
                state.set_endpoint_field_text(EndpointField::Model, text);
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_EP_API_KEY => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus_endpoint_field(EndpointField::ApiKey);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(text) => {
                state.set_endpoint_field_text(EndpointField::ApiKey, text);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_TOGGLE_SHOW_KEY => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.show_api_key = !state.show_api_key;
                state.set_status(
                    String::from(if state.show_api_key {
                        "API Key visibility: shown on screen (still redacted in Semantic UI)"
                    } else {
                        "API Key visibility: masked"
                    }),
                    false,
                );
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_EP_SYSTEM => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus_endpoint_field(EndpointField::SystemPrompt);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(text) => {
                state.set_endpoint_field_text(EndpointField::SystemPrompt, text);
                (SemanticOutcome::Ok, SemanticSideEffect::PersistHistory)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_TEMP_DEC => match action {
            SemanticAction::Invoke => {
                state.step_temperature(-1);
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_TEMP_INC => match action {
            SemanticAction::Invoke => {
                state.step_temperature(1);
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_EP_TEMP_VAL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                if let Some(next) = parse_temp_arg(arg, state.temp_tenths) {
                    state.set_temperature_tenths(next);
                    (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
                } else {
                    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_MAX_TOK_DEC => match action {
            SemanticAction::Invoke => {
                state.step_max_tokens(false);
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_MAX_TOK_INC => match action {
            SemanticAction::Invoke => {
                state.step_max_tokens(true);
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_EP_MAX_TOK_VAL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                if let Some(next) = parse_max_tokens_arg(arg, state.max_tokens) {
                    state.set_max_tokens_value(next);
                    (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
                } else {
                    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_TEST_ENDPOINT => match action {
            SemanticAction::Invoke => {
                let probe_url = state.active_profile().probe_url();
                state.set_status(format!("Probing {probe_url} (5s timeout)..."), false);
                state.last_probe_diag = format!("Testing {probe_url}...");
                (SemanticOutcome::Ok, SemanticSideEffect::RunEndpointProbe)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_SAVE_CONFIG => match action {
            SemanticAction::Invoke => {
                state.set_status(
                    String::from("Saved config & conversations to /home/.appdata/modchat"),
                    false,
                );
                (SemanticOutcome::Ok, SemanticSideEffect::PersistAll)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_RESET_PROVIDER => match action {
            SemanticAction::Invoke => {
                state.reset_active_provider();
                (SemanticOutcome::Ok, SemanticSideEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_JUMP_INSPECTOR => match action {
            SemanticAction::Invoke => {
                state.switch_tab(Tab::Inspector);
                state.inspector_scroll_lines = 0;
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_EP_DIAG => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}

fn handle_inspector_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    match node_id {
        NODE_INSP_SUB_REQUEST => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.select_inspector_sub(InspectorSubTab::Request);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INSP_SUB_RESPONSE => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.select_inspector_sub(InspectorSubTab::Response);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INSP_SUB_TRACE => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.select_inspector_sub(InspectorSubTab::Trace);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_COPY_INSPECTOR => match action {
            SemanticAction::Invoke => {
                state.set_status(String::from("Copied inspector wire view"), false);
                (SemanticOutcome::Ok, SemanticSideEffect::CopyInspector)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INSP_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                state.inspector_scroll_lines = state.inspector_scroll_lines.saturating_sub(4);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INSP_SCROLL_DOWN => match action {
            SemanticAction::Invoke => {
                state.inspector_scroll_lines = state.inspector_scroll_lines.saturating_add(4);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INSP_BODY_DOC => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if apply_inspector_scroll(state, dir) {
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INSP_KPI_PROTO | NODE_INSP_KPI_MSGS | NODE_INSP_KPI_CTX | NODE_INSP_KPI_STATUS => {
            (SemanticOutcome::Unsupported, SemanticSideEffect::None)
        }
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role as SemRole,
        SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SECRET, ST_SELECTED,
    };
    use crate::json::parse_json;
    use crate::layout::{wrap_composer_with_caret, WIN_H, WIN_W};

    fn assert_unique_interactive_labels(tree: &SemanticTree) {
        let mut labels: Vec<&str> = Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label.as_str()),
                    "duplicate interactive semantic label '{}' (node {})",
                    n.label,
                    n.id
                );
                labels.push(n.label.as_str());
            }
        }
    }

    #[test]
    fn semantic_tree_valid_across_all_tabs_and_states() {
        let lay = Layout::compute();
        let mut st = AppState::new_with_starters();

        // 1. Default Chat tab
        let t_chat = build_semantic_tree(&st, &lay);
        t_chat.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_chat);
        assert_eq!(t_chat.find(NID_APP_CTL).unwrap().label, "ModChat AI Control");
        assert_eq!(
            t_chat.find(NODE_THREAD_ROW_BASE).unwrap().parent_id,
            NODE_THREAD_SCROLL
        );
        assert!(t_chat.find(NODE_COMPOSER).unwrap().states & ST_FOCUSED != 0);
        assert!(t_chat.find(NODE_TAB_CHAT).unwrap().states & ST_SELECTED != 0);
        assert!(!t_chat.find(NODE_CHAT_LAST_REPLY).unwrap().value.is_empty());
        assert!(!t_chat.find(NODE_STATUS_BAR).unwrap().value.is_empty());

        // 2. Empty conversation on Chat tab + >5 conversations paging
        for _ in 0..5 {
            st.new_conversation();
        }
        let t_empty = build_semantic_tree(&st, &lay);
        t_empty.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_empty);

        // 3. Endpoints tab with sensitive API key & show_api_key toggled ON
        st.switch_tab(Tab::Endpoints);
        let secret = "sk-super-secret-live-token-9999";
        st.active_profile_mut().api_key = String::from(secret);
        st.show_api_key = true;
        st.focus_endpoint_field(EndpointField::ApiKey);

        let t_ep = build_semantic_tree(&st, &lay);
        t_ep.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_ep);
        assert_eq!(t_ep.find(NODE_EP_TEMP_VAL).unwrap().role, SemRole::Slider);
        assert_eq!(t_ep.find(NODE_EP_MAX_TOK_VAL).unwrap().role, SemRole::Slider);
        let key_node = t_ep.find(NODE_EP_API_KEY).expect("API Key node present");
        assert_eq!(key_node.role, SemRole::Password);
        assert_ne!(key_node.states & ST_SECRET, 0);
        assert!(key_node.value.is_empty(), "API key value must be redacted");
        for n in t_ep.nodes() {
            assert!(
                !n.value.contains(secret) && !n.label.contains(secret),
                "raw secret leaked in node {}",
                n.id
            );
        }

        // 4. Inspector tab across all 3 subtabs (must also never leak raw secret!)
        st.switch_tab(Tab::Inspector);
        for sub in [
            InspectorSubTab::Request,
            InspectorSubTab::Response,
            InspectorSubTab::Trace,
        ] {
            st.select_inspector_sub(sub);
            let t_insp = build_semantic_tree(&st, &lay);
            t_insp.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            assert_unique_interactive_labels(&t_insp);
            for n in t_insp.nodes() {
                assert!(
                    !n.value.contains(secret) && !n.label.contains(secret),
                    "raw secret leaked in inspector node {}",
                    n.id
                );
            }
        }
    }

    #[test]
    fn semantic_act_handles_invoke_set_value_toggle_select_focus_and_not_found() {
        let lay = Layout::compute();
        let mut st = AppState::new_with_starters();

        // Unknown ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Inactive-tab ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TEST_ENDPOINT, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Unsupported action on a button -> Unsupported
        assert_eq!(
            handle_semantic_act(&mut st, NODE_NEW_CHAT, SemanticAction::SetValue("hi")),
            SemanticOutcome::Unsupported
        );

        // SetValue on Message Composer + Invoke Send Message
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_COMPOSER,
                SemanticAction::SetValue("What is 15 * 4?")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.composer, "What is 15 * 4?");
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SEND_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(st.composer.is_empty());
        assert!(st
            .current_conv()
            .last_assistant_reply()
            .unwrap()
            .contains("60"));

        // Invoke Quick Prompt chip directly
        let before_msgs = st.current_conv().messages.len();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_QUICK_CHIP_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.current_conv().messages.len(), before_msgs + 2);

        // Select preset & thread row
        assert_eq!(
            handle_semantic_act(&mut st, NODE_PRESET_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.current_conv().preset_idx, 2);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_THREAD_ROW_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_conv, 1);

        // Toggle Live HTTP Mode checkbox in toolbar
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TRANSPORT_TOGGLE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.transport, TransportMode::LiveHttp);
        let t_live = build_semantic_tree(&st, &lay);
        assert_ne!(
            t_live.find(NODE_TRANSPORT_TOGGLE).unwrap().states & ST_CHECKED,
            0
        );

        // Select Endpoints tab, Focus & SetValue on inputs, Toggle Insecure TLS, SetValue on API Key
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_ENDPOINTS, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, Tab::Endpoints);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_EP_MODEL, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_ep_field, Some(EndpointField::Model));
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_EP_MODEL,
                SemanticAction::SetValue("llama-3.3-70b")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().model, "llama-3.3-70b");

        assert_eq!(
            handle_semantic_act(
                &mut st,
                NODE_EP_API_KEY,
                SemanticAction::SetValue("sk-secret-xyz-123456")
            ),
            SemanticOutcome::Ok
        );
        assert!(!st.status_text.contains("sk-secret-xyz-123456"));
        let t_ep = build_semantic_tree(&st, &lay);
        assert!(t_ep.find(NODE_EP_API_KEY).unwrap().value.is_empty());

        assert_eq!(
            handle_semantic_act(&mut st, NODE_INSECURE_TLS, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(st.active_profile().insecure_tls);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TEMP_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.temp_tenths, 8);

        // Adjust & SetValue on Temperature & Max Tokens sliders
        assert_eq!(
            handle_semantic_act(&mut st, NODE_EP_TEMP_VAL, SemanticAction::Adjust("+4")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.temp_tenths, 12);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_EP_TEMP_VAL, SemanticAction::SetValue("1.5")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.temp_tenths, 15);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_EP_MAX_TOK_VAL, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.max_tokens, 2048);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_EP_MAX_TOK_VAL, SemanticAction::SetValue("512")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.max_tokens, 512);

        // Switch to Inspector tab & select sub-tab + scroll
        assert_eq!(
            handle_semantic_act(&mut st, NODE_JUMP_INSPECTOR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, Tab::Inspector);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INSP_SUB_TRACE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.inspector_sub, InspectorSubTab::Trace);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INSP_BODY_DOC, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.inspector_scroll_lines, 4);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_INSP_BODY_DOC, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.inspector_scroll_lines, 0);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_and_scroll() {
        let lay = Layout::compute();
        let mut st = AppState::new_with_starters();
        st.chat_scroll_max = 500;

        // Command + SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("provider openai")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_provider, ProviderKind::OpenAi);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("tab endpoints")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, Tab::Endpoints);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("temp 1.3")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.temp_tenths, 13);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("max_tokens 2048")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.max_tokens, 2048);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("endpoint.model gpt-4.1-mini")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().model, "gpt-4.1-mini");

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("endpoint.tls_insecure on")),
            SemanticOutcome::Ok
        );
        assert!(st.active_profile().insecure_tls);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("chat.new title=\"Kernel Q&A\"")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.current_conv().title, "Kernel Q&A");
        assert_eq!(st.tab, Tab::Chat);

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("chat.send What is 7 * 9?")),
            SemanticOutcome::Ok
        );
        assert!(st.current_conv().last_assistant_reply().unwrap().contains("63"));

        // Direct Scroll actions on chat feed & thread list scrollarea
        assert_eq!(
            handle_semantic_act(&mut st, NODE_CHAT_FEED_DOC, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.chat_scroll_px, 0);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_CHAT_FEED_DOC, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.chat_scroll_px, 64);

        for _ in 0..4 {
            st.new_conversation();
        }
        assert_eq!(
            handle_semantic_act(&mut st, NODE_THREAD_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.thread_page_offset, 1);

        // help, schema, status
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(st.status_text.contains("Commands"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(st.status_text.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        // Invalid commands return Unsupported
        for bad in ["", "bogus", "tab unknown", "provider x", "temp nope", "chat.select 99"] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&st, &lay).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_bounded_and_zero_api_key_leak_canary() {
        let lay = Layout::compute();
        let mut st = AppState::new_with_starters();
        st.switch_tab(Tab::Endpoints);

        let canary_password = "custom-canary-no-prefix-998877";
        let canary_bearer = "sk-modchat-live-canary-445566";

        let mut logger = SemanticLogger::new("modchat");
        let tree_ep = build_semantic_tree_for_dispatch(&st, &lay, NODE_EP_API_KEY, canary_password);
        let out1 = dispatch_action_logged(
            NODE_EP_API_KEY,
            10,
            Some(SemanticAction::SetValue(canary_password)),
            &mut logger,
            1000,
            Some(&tree_ep),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out1, SemanticOutcome::Ok);
        assert_eq!(st.active_profile().api_key, canary_password);
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        let cmd_secret = format!("endpoint.api_key api_key={canary_bearer}");
        let tree_cmd = build_semantic_tree_for_dispatch(&st, &lay, NID_APP_CTL, &cmd_secret);
        let out2 = dispatch_action_logged(
            NID_APP_CTL,
            11,
            Some(SemanticAction::SetValue(&cmd_secret)),
            &mut logger,
            1100,
            Some(&tree_cmd),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out2, SemanticOutcome::Ok);
        assert_eq!(st.active_profile().api_key, canary_bearer);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        // Even a non-prefixed command secret on endpoint.api_key must be redacted via build_semantic_tree_for_dispatch
        let cmd_raw = format!("endpoint.api_key {canary_password}");
        let tree_cmd2 = build_semantic_tree_for_dispatch(&st, &lay, NID_APP_CTL, &cmd_raw);
        let out3 = dispatch_action_logged(
            NID_APP_CTL,
            12,
            Some(SemanticAction::Command(&cmd_raw)),
            &mut logger,
            1200,
            Some(&tree_cmd2),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out3, SemanticOutcome::Ok);
        assert!(logger.last().unwrap().sensitive);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");

        for e in logger.entries() {
            assert!(!e.detail.contains(canary_password) && !e.target.contains(canary_password));
            assert!(!e.detail.contains(canary_bearer) && !e.target.contains(canary_bearer));
        }
        for e in st.sem_log.entries() {
            assert!(!e.detail.contains(canary_password) && !e.target.contains(canary_password));
            assert!(!e.detail.contains(canary_bearer) && !e.target.contains(canary_bearer));
        }

        // Standard bounded ring + coalescing + secret redaction contract
        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_file() {
        let lay = Layout::compute();
        let st = AppState::new_with_starters();
        let json = schema_json(&st, &lay);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        parse_json(&json).expect("schema_json must be strictly valid JSON");
        assert!(json.contains("\"app_id\":\"modchat\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        parse_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_state, &lay)"
        );
    }

    #[test]
    fn composer_wrapping_preserves_spaces_and_tracks_caret() {
        let (lines, cline, ccol) = wrap_composer_with_caret("hello world ", 20, 6);
        assert_eq!(lines, alloc::vec![String::from("hello world ")]);
        assert_eq!((cline, ccol), (0, 6));

        let (lines2, cline2, ccol2) = wrap_composer_with_caret("alpha beta gamma", 11, 13);
        assert_eq!(lines2.len(), 2);
        assert_eq!(lines2[0], "alpha beta ");
        assert_eq!(lines2[1], "gamma");
        assert_eq!((cline2, ccol2), (1, 2));
    }

    #[test]
    fn semantic_thread_lifecycle_fingerprint_and_short_secret_masking() {
        let lay = Layout::compute();
        let mut st = AppState::new_with_starters();

        let fp_before = build_semantic_tree(&st, &lay).fingerprint();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_NEW_CHAT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.conversations.len(), 4);
        assert_eq!(st.active_conv, 0);
        let fp_after_new = build_semantic_tree(&st, &lay).fingerprint();
        assert_ne!(fp_before, fp_after_new);

        // Keyboard thread stepping auto-updates active thread & pages cleanly
        assert!(st.step_conversation(1));
        assert_eq!(st.active_conv, 1);
        assert!(st.step_conversation(-1));
        assert_eq!(st.active_conv, 0);
        assert!(!st.step_conversation(-1));

        // Delete active chat via semantic act
        assert_eq!(
            handle_semantic_act(&mut st, NODE_THREAD_DELETE_ACTIVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.conversations.len(), 3);

        // Short secrets (< 12 chars) never expose trailing characters
        assert_eq!(crate::engine::mask_secret("short123"), "********");
        assert_eq!(crate::engine::mask_secret(""), "(none)");
    }
}
