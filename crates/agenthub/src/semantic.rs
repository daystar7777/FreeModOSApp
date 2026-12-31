//! Cross-target OS-Native Semantic Control v3 builder, command schema, and `OP_SEMANTIC_ACT` router for AgentHub.
//!
//! CRITICAL SECURITY INVARIANT (ZERO-LEAK):
//! - NEVER publish ANY raw `ProviderProfile::api_key` characters in ANY `SemanticNode.label`
//!   or `SemanticNode.value` across ALL 4 tabs!
//! - `NODE_INPUT_PROV_API_KEY` MUST ALWAYS use `tree.password(...)` (`Role::Password` + `ST_SECRET`,
//!   empty value `""`).
//! - Total nodes per active tab strictly <= 96 (`app_semantic::MAX_NODES`), all rects in-bounds
//!   `900x600`, reserved `NID_APP_CTL` (`id=1`), `CAP_*` bits, sliders, scrollareas, and `parent_id` links.

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::engine::{quick_prompt_text, truncate_ellipsis, AppTab, FocusField, HubState, Layout};
use crate::model::{AgentFilter, ProviderKind, SendMode, SystemPreset, KEY_MASK_DISPLAY};

// ---------------------------------------------------------------------------
// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved by app_semantic)
// ---------------------------------------------------------------------------

// Global Toolbar & Navigation (10..19)
pub const NODE_TAB_CHAT: u32 = 10;
pub const NODE_TAB_RAG: u32 = 11;
pub const NODE_TAB_AGENTS: u32 = 12;
pub const NODE_TAB_PROVIDERS: u32 = 13;
pub const NODE_BTN_SAVE: u32 = 14;
pub const NODE_BTN_EXPORT_MD: u32 = 15;
pub const NODE_BTN_EXPORT_PDF: u32 = 16;
pub const NODE_BTN_EXPORT_JSON: u32 = 17;

// Tab 1: Chat & Models (20..48)
pub const NODE_CHAT_PROV_BASE: u32 = 20; // 20..=25 (6 providers)
pub const NODE_BTN_MODEL_PREV: u32 = 26;
pub const NODE_BTN_MODEL_NEXT: u32 = 27;
pub const NODE_BTN_TEMP_DEC: u32 = 28;
pub const NODE_BTN_TEMP_INC: u32 = 29;
pub const NODE_BTN_MAXTOK_DEC: u32 = 30;
pub const NODE_BTN_MAXTOK_INC: u32 = 31;
pub const NODE_PRESET_BASE: u32 = 32; // 32..=35 (4 system presets)
pub const NODE_CHK_ATTACH_RAG: u32 = 36;
pub const NODE_BTN_MODE_TOGGLE: u32 = 37;
pub const NODE_BTN_NEW_CHAT: u32 = 38;
pub const NODE_BTN_CLEAR_CHAT: u32 = 39;
pub const NODE_BTN_CHAT_UP: u32 = 40;
pub const NODE_BTN_CHAT_DOWN: u32 = 41;
pub const NODE_QUICK_PROMPT_BASE: u32 = 42; // 42..=44 (3 quick prompts)
pub const NODE_INPUT_CHAT_PROMPT: u32 = 45;
pub const NODE_BTN_SEND_OFFLINE: u32 = 46;
pub const NODE_BTN_SEND_LIVE: u32 = 47;
pub const NODE_DOC_CHAT_TRANSCRIPT: u32 = 48;

// Tab 2: Knowledge RAG (49..68)
pub const NODE_RAG_DOC_SCROLL: u32 = 49;
pub const NODE_BTN_RAG_INDEX: u32 = 50;
pub const NODE_BTN_RAG_RESET: u32 = 51;
pub const NODE_CHK_RAG_TAB_ATTACH: u32 = 52;
pub const NODE_RAG_DOC_BASE: u32 = 53; // 53..=58 (6 visible doc items)
pub const NODE_BTN_RAG_DOC_PREV: u32 = 59;
pub const NODE_BTN_RAG_DOC_NEXT: u32 = 60;
pub const NODE_INPUT_RAG_QUERY: u32 = 61;
pub const NODE_BTN_RAG_SEARCH: u32 = 62;
pub const NODE_BTN_RAG_CLEAR: u32 = 63;
pub const NODE_RAG_HIT_BASE: u32 = 64; // 64..=66 (top-3 BM25 hits)
pub const NODE_BTN_RAG_USE_CHAT: u32 = 67;
pub const NODE_DOC_RAG_INSPECTOR: u32 = 68;

// Tab 3: CLI & Desktop Agents + MCP Registry (69..94)
pub const NODE_AGENT_LIST_SCROLL: u32 = 69;
pub const NODE_AGENT_FILTER_BASE: u32 = 70; // 70..=73 (4 filter pills)
pub const NODE_BTN_AGENTS_RESCAN: u32 = 74;
pub const NODE_AGENT_ROW_BASE: u32 = 75; // 75..=80 (6 visible agents)
pub const NODE_BTN_AGENT_PREV: u32 = 81;
pub const NODE_BTN_AGENT_NEXT: u32 = 82;
pub const NODE_BTN_AGENT_LAUNCH: u32 = 83;
pub const NODE_BTN_AGENT_COPY_CMD: u32 = 84;
pub const NODE_BTN_MCP_PROBE: u32 = 85;
pub const NODE_MCP_ROW_BASE: u32 = 86; // 86..=90 (5 MCP servers)
pub const NODE_BTN_MCP_TOGGLE: u32 = 91;
pub const NODE_DOC_MCP_INSPECTOR: u32 = 92;
pub const NODE_MCP_LIST_SCROLL: u32 = 93;

// Tab 4: Providers & Zero-Leak BYOK (99..117)
pub const NODE_PROV_LIST_SCROLL: u32 = 99;
pub const NODE_PROV_CARD_BASE: u32 = 100; // 100..=105 (6 providers)
pub const NODE_INPUT_PROV_URL: u32 = 106;
pub const NODE_INPUT_PROV_MODEL: u32 = 107;
pub const NODE_BTN_PROV_MODEL_CYCLE: u32 = 108;
pub const NODE_INPUT_PROV_API_KEY: u32 = 109; // Role::Password + ST_SECRET, ALWAYS value=""
pub const NODE_BTN_CLEAR_KEY: u32 = 110;
pub const NODE_BTN_TIMEOUT_DEC: u32 = 111;
pub const NODE_BTN_TIMEOUT_INC: u32 = 112;
pub const NODE_CHK_VERIFY_TLS: u32 = 113;
pub const NODE_BTN_TEST_ENDPOINT: u32 = 114;
pub const NODE_BTN_RESET_PROV: u32 = 115;
pub const NODE_BTN_SAVE_REDACTED: u32 = 116;
pub const NODE_DOC_WIRE_PREVIEW: u32 = 117;

// Readouts, Sliders & Status Nodes (120..127)
pub const NODE_STATUS_BAR: u32 = 120;
pub const NODE_LBL_TOKEN_EST: u32 = 121;
pub const NODE_LBL_MODEL_ACTIVE: u32 = 122;
pub const NODE_LBL_TEMP_VAL: u32 = 123;
pub const NODE_LBL_MAXTOK_VAL: u32 = 124;
pub const NODE_LBL_RAG_STATS: u32 = 125;
pub const NODE_LBL_SEC_SHIELD: u32 = 126;
pub const NODE_LBL_TIMEOUT_VAL: u32 = 127;

/// Complete declarative Semantic Control v3 command surface exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<chat|rag|agents|providers>",
        summary: "Switch active AgentHub tab",
    },
    CommandSpec {
        verb: "provider",
        args: "<ollama|openai|anthropic|gemini|openrouter|custom|0..5>",
        summary: "Select active AI provider profile",
    },
    CommandSpec {
        verb: "model",
        args: "<next|prev|MODEL_ID>",
        summary: "Cycle or set active provider model",
    },
    CommandSpec {
        verb: "temp",
        args: "<+N|-N|=N|0.0..2.0|inc|dec|min|max>",
        summary: "Adjust sampling temperature",
    },
    CommandSpec {
        verb: "max_tokens",
        args: "<inc|dec|256..8192>",
        summary: "Adjust max response token limit",
    },
    CommandSpec {
        verb: "preset",
        args: "<coding|architect|translator|docs|0..3>",
        summary: "Select system prompt preset",
    },
    CommandSpec {
        verb: "rag.attach",
        args: "<on|off|toggle>",
        summary: "Toggle Top-3 RAG context attachment",
    },
    CommandSpec {
        verb: "mode",
        args: "<offline|live|toggle>",
        summary: "Switch Offline RAG vs Live API send mode",
    },
    CommandSpec {
        verb: "chat.send",
        args: "[TEXT]",
        summary: "Send prompt in Offline RAG mode",
    },
    CommandSpec {
        verb: "chat.send_live",
        args: "[TEXT]",
        summary: "Send prompt to configured Live API endpoint",
    },
    CommandSpec {
        verb: "chat.quick",
        args: "<0|1|2>",
        summary: "Run built-in quick prompt",
    },
    CommandSpec {
        verb: "chat.new",
        args: "",
        summary: "Start new chat session",
    },
    CommandSpec {
        verb: "chat.clear",
        args: "",
        summary: "Clear conversation messages",
    },
    CommandSpec {
        verb: "chat.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll chat transcript",
    },
    CommandSpec {
        verb: "rag.search",
        args: "[QUERY]",
        summary: "Run local BM25 RAG search (empty clears)",
    },
    CommandSpec {
        verb: "rag.index",
        args: "",
        summary: "Index /home documents into local BM25 RAG",
    },
    CommandSpec {
        verb: "rag.reset",
        args: "",
        summary: "Reset RAG store to built-in docs",
    },
    CommandSpec {
        verb: "rag.use_chat",
        args: "",
        summary: "Attach active RAG query to Chat composer",
    },
    CommandSpec {
        verb: "agent.filter",
        args: "<all|installed|cli|desktop>",
        summary: "Filter CLI & Desktop agent catalog",
    },
    CommandSpec {
        verb: "agent.select",
        args: "<idx|id>",
        summary: "Select agent in catalog",
    },
    CommandSpec {
        verb: "agent.rescan",
        args: "",
        summary: "Rescan installed agents and MCP binaries",
    },
    CommandSpec {
        verb: "agent.launch",
        args: "",
        summary: "Launch selected agent or open installer terminal",
    },
    CommandSpec {
        verb: "agent.copy_cmd",
        args: "",
        summary: "Copy pkg install command for selected agent",
    },
    CommandSpec {
        verb: "mcp.select",
        args: "<idx|id>",
        summary: "Select local MCP server",
    },
    CommandSpec {
        verb: "mcp.toggle",
        args: "",
        summary: "Toggle selected MCP server enabled state",
    },
    CommandSpec {
        verb: "provider.url",
        args: "<URL>",
        summary: "Set active provider endpoint URL",
    },
    CommandSpec {
        verb: "provider.timeout",
        args: "<+N|-N|=N|2..15>",
        summary: "Adjust provider HTTP timeout in seconds",
    },
    CommandSpec {
        verb: "provider.tls",
        args: "<on|off|toggle>",
        summary: "Toggle TLS certificate verification",
    },
    CommandSpec {
        verb: "provider.clear_key",
        args: "",
        summary: "Clear and volatile-zeroize active API key",
    },
    CommandSpec {
        verb: "provider.test",
        args: "",
        summary: "Probe active provider endpoint live",
    },
    CommandSpec {
        verb: "provider.reset",
        args: "",
        summary: "Reset active provider defaults (zeroizes key)",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save redacted workspace JSON to appdata",
    },
    CommandSpec {
        verb: "export",
        args: "<md|pdf|json>",
        summary: "Export chat/workspace (zero-leak redacted)",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available AgentHub commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full provider, RAG, agent, and MCP status",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticSideEffect {
    None,
    SaveWorkspace,
    ExportMd,
    ExportPdf,
    ExportJson,
    SendLive,
    IndexHome,
    RescanAgents,
    LaunchSelectedAgent,
    CopyAgentInstallCmd,
    TestEndpointLive,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for AgentHub.
pub fn schema_json(state: &HubState, lay: &Layout) -> String {
    let tree = build_semantic_tree(state, lay);
    format_schema_json("agenthub", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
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

/// Build the bounded, zero-leak OS-Native Semantic Control v3 Tree for the active tab.
pub fn build_semantic_tree(state: &HubState, lay: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved root Command/Action Controller (`NID_APP_CTL = 1`, zero-leak summary)
    let prof = state.active_profile();
    let ctl_summary = format!(
        "tab={} prov={} model={} mode={} rag={} msgs={}",
        state.tab.id(),
        state.active_provider.id(),
        truncate_ellipsis(&prof.model, 24),
        if state.send_mode == SendMode::LiveApi {
            "live"
        } else {
            "offline"
        },
        if state.attach_rag { "on" } else { "off" },
        state.messages.len(),
    );
    tree.app_control(lay.app_ctl_rect, "AgentHub Control", &ctl_summary);

    // Global Workspace Tabs & Actions
    for (i, tab) in AppTab::ALL.iter().enumerate() {
        tree.tab(
            NODE_TAB_CHAT + i as u32,
            lay.tabs[i],
            tab.label(),
            state.tab == *tab,
            false,
        );
    }
    tree.button(NODE_BTN_SAVE, lay.btn_save, "Save Workspace", true, false);
    tree.button(NODE_BTN_EXPORT_MD, lay.btn_exp_md, "Export Markdown", true, false);
    tree.button(NODE_BTN_EXPORT_PDF, lay.btn_exp_pdf, "Export PDF", true, false);
    tree.button(
        NODE_BTN_EXPORT_JSON,
        lay.btn_exp_json,
        "Export Redacted JSON",
        true,
        false,
    );

    match state.tab {
        AppTab::Chat => build_chat_nodes(&mut tree, state, lay),
        AppTab::Rag => build_rag_nodes(&mut tree, state, lay),
        AppTab::Agents => build_agents_nodes(&mut tree, state, lay),
        AppTab::Providers => build_providers_nodes(&mut tree, state, lay),
    }

    tree.label_val(NODE_STATUS_BAR, lay.status_bar, "Status", &state.status);
    tree
}

fn build_chat_nodes(tree: &mut SemanticTree, state: &HubState, lay: &Layout) {
    let prof = state.active_profile();
    for (i, kind) in ProviderKind::ALL.iter().enumerate() {
        tree.button(
            NODE_CHAT_PROV_BASE + i as u32,
            lay.chat_providers[i],
            &format!("Provider {}", kind.name()),
            true,
            state.active_provider == *kind,
        );
    }

    tree.button(NODE_BTN_MODEL_PREV, lay.btn_model_prev, "Previous Model", true, false);
    tree.label_val(NODE_LBL_MODEL_ACTIVE, lay.model_box, "Active Model", &prof.model);
    tree.button(NODE_BTN_MODEL_NEXT, lay.btn_model_next, "Next Model", true, false);

    tree.slider(
        NODE_LBL_TEMP_VAL,
        lay.lbl_temp,
        "Temperature",
        &format!("{}.{}", state.temp_tenths / 10, state.temp_tenths % 10),
        true,
        false,
    );
    tree.button(NODE_BTN_TEMP_DEC, lay.btn_temp_dec, "Decrease Temperature", true, false);
    tree.button(NODE_BTN_TEMP_INC, lay.btn_temp_inc, "Increase Temperature", true, false);

    tree.slider(
        NODE_LBL_MAXTOK_VAL,
        lay.lbl_maxtok,
        "Max Tokens",
        &format!("{}", state.max_tokens),
        true,
        false,
    );
    tree.button(
        NODE_BTN_MAXTOK_DEC,
        lay.btn_maxtok_dec,
        "Decrease Max Tokens",
        true,
        false,
    );
    tree.button(
        NODE_BTN_MAXTOK_INC,
        lay.btn_maxtok_inc,
        "Increase Max Tokens",
        true,
        false,
    );

    for (i, preset) in SystemPreset::ALL.iter().enumerate() {
        tree.button(
            NODE_PRESET_BASE + i as u32,
            lay.chat_presets[i],
            &format!("Preset {}", preset.name()),
            true,
            state.preset == *preset,
        );
    }

    tree.checkbox(
        NODE_CHK_ATTACH_RAG,
        lay.chk_attach_rag,
        "Attach Top-3 RAG Context",
        state.attach_rag,
        true,
    );
    tree.button(
        NODE_BTN_MODE_TOGGLE,
        lay.btn_mode_toggle,
        &format!("Send Mode {}", state.send_mode.label()),
        true,
        state.send_mode == SendMode::LiveApi,
    );
    tree.button(NODE_BTN_NEW_CHAT, lay.btn_new_chat, "New Chat", true, false);
    tree.button(NODE_BTN_CLEAR_CHAT, lay.btn_clear_chat, "Clear Chat", true, false);

    tree.label_val(
        NODE_LBL_TOKEN_EST,
        lay.token_card,
        "Token Estimate",
        &format!(
            "~{} tok | {} msgs | RAG {}",
            state.estimated_tokens,
            state.messages.len(),
            if state.attach_rag { "ON" } else { "OFF" }
        ),
    );

    tree.button(NODE_BTN_CHAT_UP, lay.btn_chat_up, "Scroll Chat Up", true, false);
    tree.button(NODE_BTN_CHAT_DOWN, lay.btn_chat_down, "Scroll Chat Down", true, false);

    let last_msg = state
        .messages
        .last()
        .map(|m| truncate_ellipsis(&m.content, 80))
        .unwrap_or_else(|| String::from("(Empty conversation)"));
    tree.document(
        NODE_DOC_CHAT_TRANSCRIPT,
        lay.chat_viewport,
        "Chat Transcript",
        &last_msg,
        false,
    );

    for i in 0..3 {
        tree.button(
            NODE_QUICK_PROMPT_BASE + i as u32,
            lay.quick_chips[i],
            &format!(
                "Quick Prompt {}: {}",
                i + 1,
                truncate_ellipsis(quick_prompt_text(i), 36)
            ),
            true,
            false,
        );
    }

    tree.textbox(
        NODE_INPUT_CHAT_PROMPT,
        lay.in_chat_prompt,
        "Chat Prompt Input",
        &state.chat_input,
        state.focus == FocusField::ChatInput,
    );
    tree.button(
        NODE_BTN_SEND_OFFLINE,
        lay.btn_send_offline,
        "Send Offline RAG",
        true,
        false,
    );
    tree.button(NODE_BTN_SEND_LIVE, lay.btn_send_live, "Send Live API", true, false);
}

fn build_rag_nodes(tree: &mut SemanticTree, state: &HubState, lay: &Layout) {
    tree.button(
        NODE_BTN_RAG_INDEX,
        lay.btn_rag_index,
        "Index /home Documents",
        true,
        false,
    );
    tree.button(
        NODE_BTN_RAG_RESET,
        lay.btn_rag_reset,
        "Reset Built-in Docs",
        true,
        false,
    );
    tree.checkbox(
        NODE_CHK_RAG_TAB_ATTACH,
        lay.chk_rag_tab_attach,
        "Attach Top-3 RAG Context",
        state.attach_rag,
        true,
    );

    let start = state.rag_doc_page * 6;
    tree.scrollarea(
        NODE_RAG_DOC_SCROLL,
        Rect::from_xywh(14, 138, 264, 18),
        "Indexed RAG Documents",
        &format!(
            "page {} ({} docs)",
            state.rag_doc_page + 1,
            state.rag_docs.len()
        ),
    );
    for i in 0..6 {
        let idx = start + i;
        if let Some(doc) = state.rag_docs.get(idx) {
            tree.list_item_in(
                NODE_RAG_DOC_BASE + i as u32,
                NODE_RAG_DOC_SCROLL,
                lay.rag_doc_rows[i],
                &format!("RAG Doc: {}", truncate_ellipsis(&doc.title, 44)),
                &format!("{} ({} chunks)", doc.path, doc.chunk_count),
                state.rag_selected_doc == idx,
            );
        } else {
            tree.list_item_in(
                NODE_RAG_DOC_BASE + i as u32,
                NODE_RAG_DOC_SCROLL,
                lay.rag_doc_rows[i],
                &format!("Empty RAG Slot {}", i + 1),
                "",
                false,
            );
        }
    }

    tree.button(
        NODE_BTN_RAG_DOC_PREV,
        lay.btn_rag_doc_prev,
        "Previous RAG Docs Page",
        state.rag_doc_page > 0,
        false,
    );
    tree.button(
        NODE_BTN_RAG_DOC_NEXT,
        lay.btn_rag_doc_next,
        "Next RAG Docs Page",
        start + 6 < state.rag_docs.len(),
        false,
    );
    tree.label_val(
        NODE_LBL_RAG_STATS,
        lay.rag_stats_card,
        "RAG Index Stats",
        &format!("{} docs / {} chunks", state.rag_docs.len(), state.rag_chunks.len()),
    );

    tree.textbox(
        NODE_INPUT_RAG_QUERY,
        lay.in_rag_query,
        "RAG BM25 Search Query",
        &state.rag_query,
        state.focus == FocusField::RagQuery,
    );
    tree.button(NODE_BTN_RAG_SEARCH, lay.btn_rag_search, "Run RAG Search", true, false);
    tree.button(NODE_BTN_RAG_CLEAR, lay.btn_rag_clear, "Clear RAG Query", true, false);

    for i in 0..3 {
        if let Some(hit) = state.rag_hits.get(i) {
            tree.list_item(
                NODE_RAG_HIT_BASE + i as u32,
                lay.rag_hit_cards[i],
                &format!("RAG Hit #{} {}", i + 1, hit.citation),
                &format!("score={} {}", hit.score, truncate_ellipsis(&hit.snippet, 56)),
                state.rag_selected_hit == i,
            );
        } else {
            tree.list_item(
                NODE_RAG_HIT_BASE + i as u32,
                lay.rag_hit_cards[i],
                &format!("RAG Hit Slot #{}", i + 1),
                "No match",
                false,
            );
        }
    }

    let inspect_val = state
        .rag_hits
        .get(state.rag_selected_hit)
        .map(|h| format!("{} {}", h.citation, truncate_ellipsis(&h.snippet, 64)))
        .or_else(|| {
            state
                .rag_docs
                .get(state.rag_selected_doc)
                .map(|d| format!("[source:{}] {}", d.path, truncate_ellipsis(&d.title, 52)))
        })
        .unwrap_or_else(|| String::from("No document selected"));
    tree.document(
        NODE_DOC_RAG_INSPECTOR,
        lay.rag_inspector,
        "RAG Document Inspector",
        &inspect_val,
        false,
    );
    tree.button(
        NODE_BTN_RAG_USE_CHAT,
        lay.btn_rag_use_in_chat,
        "Use RAG Query in Chat",
        true,
        false,
    );
}

fn build_agents_nodes(tree: &mut SemanticTree, state: &HubState, lay: &Layout) {
    for (i, f) in AgentFilter::ALL.iter().enumerate() {
        tree.button(
            NODE_AGENT_FILTER_BASE + i as u32,
            lay.agent_filters[i],
            &format!("Filter Agents {}", f.label()),
            true,
            state.agent_filter == *f,
        );
    }
    tree.button(
        NODE_BTN_AGENTS_RESCAN,
        lay.btn_agents_rescan,
        "Rescan Installed Agents",
        true,
        false,
    );

    let indices = state.filtered_agent_indices();
    let start = state.agent_page * 6;
    tree.scrollarea(
        NODE_AGENT_LIST_SCROLL,
        lay.agent_page_lbl,
        "CLI & Desktop Agents List",
        &format!("page {} ({} matching)", state.agent_page + 1, indices.len()),
    );
    for i in 0..6 {
        if let Some(&ag_idx) = indices.get(start + i) {
            let ag = &state.agents[ag_idx];
            let st_txt = if ag.installed {
                format!("Installed: {}", ag.resolved_path)
            } else {
                format!("Available: {}", ag.install_cmd())
            };
            tree.list_item_in(
                NODE_AGENT_ROW_BASE + i as u32,
                NODE_AGENT_LIST_SCROLL,
                lay.agent_rows[i],
                &format!("Agent {} [{}]", ag.name, ag.kind.badge()),
                &st_txt,
                state.selected_agent_idx == ag_idx,
            );
        } else {
            tree.list_item_in(
                NODE_AGENT_ROW_BASE + i as u32,
                NODE_AGENT_LIST_SCROLL,
                lay.agent_rows[i],
                &format!("Agent Slot {}", i + 1),
                "",
                false,
            );
        }
    }

    tree.button(
        NODE_BTN_AGENT_PREV,
        lay.btn_agent_prev,
        "Previous Agents Page",
        state.agent_page > 0,
        false,
    );
    tree.button(
        NODE_BTN_AGENT_NEXT,
        lay.btn_agent_next,
        "Next Agents Page",
        start + 6 < indices.len(),
        false,
    );
    tree.button(
        NODE_BTN_AGENT_LAUNCH,
        lay.btn_agent_launch,
        "One-Click Launch Agent",
        state.selected_agent().is_some(),
        false,
    );
    tree.button(
        NODE_BTN_AGENT_COPY_CMD,
        lay.btn_agent_copy_cmd,
        "Copy pkg install Command",
        state.selected_agent().is_some(),
        false,
    );

    tree.scrollarea(
        NODE_MCP_LIST_SCROLL,
        lay.mcp_hdr,
        "MCP Server Registry List",
        &format!("{} servers", state.mcp_servers.len()),
    );
    tree.button(NODE_BTN_MCP_PROBE, lay.btn_mcp_probe, "Probe MCP Tools", true, false);
    for (i, srv) in state.mcp_servers.iter().enumerate().take(5) {
        tree.list_item_in(
            NODE_MCP_ROW_BASE + i as u32,
            NODE_MCP_LIST_SCROLL,
            lay.mcp_rows[i],
            &format!("MCP Server {}", srv.name),
            &format!(
                "{} | {} | {} tools",
                srv.transport,
                if srv.enabled { "ON" } else { "OFF" },
                srv.tools.len()
            ),
            state.selected_mcp_idx == i,
        );
    }

    let mcp_info = state
        .mcp_servers
        .get(state.selected_mcp_idx)
        .map(|s| format!("{} ({}) tools: {}", s.name, s.endpoint, s.tools.join(", ")))
        .unwrap_or_else(|| String::from("No MCP server selected"));
    tree.document(
        NODE_DOC_MCP_INSPECTOR,
        lay.mcp_inspector,
        "MCP Tool Registry Inspector",
        &mcp_info,
        false,
    );
    tree.button(
        NODE_BTN_MCP_TOGGLE,
        lay.btn_mcp_toggle,
        "Toggle Selected MCP Server",
        state.mcp_servers.get(state.selected_mcp_idx).is_some(),
        state
            .mcp_servers
            .get(state.selected_mcp_idx)
            .map(|s| s.enabled)
            .unwrap_or(false),
    );
}

fn build_providers_nodes(tree: &mut SemanticTree, state: &HubState, lay: &Layout) {
    tree.scrollarea(
        NODE_PROV_LIST_SCROLL,
        Rect::from_xywh(14, 72, 236, 20),
        "AI Provider Profiles",
        state.active_provider.name(),
    );
    for (i, kind) in ProviderKind::ALL.iter().enumerate() {
        let p = &state.profiles[i];
        let badge = if p.has_key() {
            KEY_MASK_DISPLAY
        } else if !kind.requires_key() {
            "Local"
        } else {
            "No Key"
        };
        tree.list_item_in(
            NODE_PROV_CARD_BASE + i as u32,
            NODE_PROV_LIST_SCROLL,
            lay.prov_cards[i],
            &format!("Configure {}", kind.name()),
            &format!("{} ({})", p.model, badge),
            state.active_provider == *kind,
        );
    }

    let prof = state.active_profile();
    tree.textbox(
        NODE_INPUT_PROV_URL,
        lay.in_prov_url,
        "Provider Endpoint URL",
        &prof.endpoint_url,
        state.focus == FocusField::ProviderUrl,
    );
    tree.textbox(
        NODE_INPUT_PROV_MODEL,
        lay.in_prov_model,
        "Provider Model ID",
        &prof.model,
        state.focus == FocusField::ProviderModel,
    );
    tree.button(
        NODE_BTN_PROV_MODEL_CYCLE,
        lay.btn_prov_model_cycle,
        "Cycle Preset Model",
        true,
        false,
    );

    // MANDATORY SECURITY INVARIANT:
    // ALWAYS Role::Password + ST_SECRET with EMPTY "" semantic value!
    tree.password(
        NODE_INPUT_PROV_API_KEY,
        lay.in_prov_api_key,
        "API Key (Zero-Leak Password)",
        state.focus == FocusField::ProviderApiKey,
    );
    tree.button(
        NODE_BTN_CLEAR_KEY,
        lay.btn_clear_key,
        "Clear and Zeroize API Key",
        true,
        false,
    );

    tree.slider(
        NODE_LBL_TIMEOUT_VAL,
        lay.lbl_prov_timeout,
        "HTTP Timeout",
        &format!("{}s", prof.timeout_sec),
        true,
        false,
    );
    tree.button(
        NODE_BTN_TIMEOUT_DEC,
        lay.btn_timeout_dec,
        "Decrease Timeout",
        true,
        false,
    );
    tree.button(
        NODE_BTN_TIMEOUT_INC,
        lay.btn_timeout_inc,
        "Increase Timeout",
        true,
        false,
    );
    tree.checkbox(
        NODE_CHK_VERIFY_TLS,
        lay.chk_verify_tls,
        "Verify TLS Certificate",
        prof.verify_tls,
        true,
    );

    tree.button(
        NODE_BTN_TEST_ENDPOINT,
        lay.btn_test_endpoint,
        "Test Endpoint Live",
        true,
        false,
    );
    tree.button(
        NODE_BTN_RESET_PROV,
        lay.btn_reset_provider,
        "Reset Provider Defaults",
        true,
        false,
    );
    tree.button(
        NODE_BTN_SAVE_REDACTED,
        lay.btn_save_redacted,
        "Save Redacted Provider Config",
        true,
        false,
    );

    tree.label_val(
        NODE_LBL_SEC_SHIELD,
        lay.sec_shield_box,
        "Zero-Leak BYOK Guard",
        if prof.has_key() {
            "Key configured (masked ********, ST_SECRET, never exported)"
        } else {
            "No key stored (Role::Password + ST_SECRET active)"
        },
    );

    // Redacted summary ONLY — never includes any raw API key!
    let preview_summary = format!(
        "POST {} | auth={} | model={}",
        prof.endpoint_url,
        if prof.has_key() {
            KEY_MASK_DISPLAY
        } else {
            "none"
        },
        prof.model
    );
    tree.document(
        NODE_DOC_WIRE_PREVIEW,
        lay.wire_preview_box,
        "Redacted Request Envelope Preview",
        &preview_summary,
        false,
    );
}

fn unquote_arg(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_bool_arg(s: &str) -> Option<bool> {
    let t = s.trim();
    if verb_eq(t, "on") || verb_eq(t, "true") || verb_eq(t, "1") || verb_eq(t, "yes") {
        Some(true)
    } else if verb_eq(t, "off") || verb_eq(t, "false") || verb_eq(t, "0") || verb_eq(t, "no") {
        Some(false)
    } else {
        None
    }
}

/// Pure-integer temperature parser (`"0.7"`, `"1.5"`, `"+2"`, `"-1"`, `"inc"`, `"dec"`, `"min"`, `"max"`, `"7"`).
fn parse_temp_tenths(raw: &str, current: i32) -> Option<i32> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let clean = s.strip_prefix('=').unwrap_or(s).trim();
    if let Some(dot) = clean.find('.') {
        let w_str = &clean[..dot];
        let f_str = &clean[dot + 1..];
        if w_str.is_empty() || f_str.is_empty() || !w_str.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let whole = w_str.parse::<i32>().ok()?;
        let first_frac = f_str.as_bytes()[0];
        if !first_frac.is_ascii_digit() || !f_str.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let frac = (first_frac - b'0') as i32;
        return Some((whole.saturating_mul(10) + frac).clamp(0, 20));
    }
    parse_adjust_delta(s, current, 1, 0, 20)
}

fn apply_max_tokens_arg(state: &mut HubState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "inc") {
        state.step_max_tokens(true);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "dec") {
        state.step_max_tokens(false);
        return SemanticOutcome::Ok;
    }
    let Some(next) = parse_adjust_delta(s, state.max_tokens as i32, 256, 256, 8192) else {
        return SemanticOutcome::Unsupported;
    };
    state.max_tokens = next as u32;
    state.set_status(format!("Max tokens set to {}", state.max_tokens), false);
    SemanticOutcome::Ok
}

fn apply_timeout_arg(state: &mut HubState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    let clean = s
        .strip_suffix('s')
        .or_else(|| s.strip_suffix('S'))
        .unwrap_or(s)
        .trim();
    let cur = state.active_profile().timeout_sec as i32;
    let Some(next) = parse_adjust_delta(clean, cur, 1, 2, 15) else {
        return SemanticOutcome::Unsupported;
    };
    state.active_profile_mut().timeout_sec = next as u16;
    state.set_status(format!("HTTP timeout set to {}s", next), false);
    SemanticOutcome::Ok
}

fn handle_chat_scroll(state: &mut HubState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_idx = state.messages.len().saturating_sub(1);
    if verb_eq(s, "up") {
        state.chat_scroll = state.chat_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        state.chat_scroll = (state.chat_scroll + 1).min(max_idx);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.chat_scroll = state.chat_scroll.saturating_sub(4);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.chat_scroll = (state.chat_scroll + 4).min(max_idx);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.chat_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.chat_scroll = max_idx;
    } else if let Some(v) = parse_adjust_delta(s, state.chat_scroll as i32, 1, 0, max_idx as i32) {
        state.chat_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    SemanticOutcome::Ok
}

fn parse_provider(arg: &str) -> Option<ProviderKind> {
    let t = arg.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return (idx < ProviderKind::ALL.len()).then_some(ProviderKind::from_index(idx));
    }
    if verb_eq(t, "ollama") || verb_eq(t, "local") {
        Some(ProviderKind::OllamaLocal)
    } else if verb_eq(t, "openai") {
        Some(ProviderKind::OpenAi)
    } else if verb_eq(t, "anthropic") || verb_eq(t, "claude") {
        Some(ProviderKind::Anthropic)
    } else if verb_eq(t, "gemini") || verb_eq(t, "google") {
        Some(ProviderKind::Gemini)
    } else if verb_eq(t, "openrouter") {
        Some(ProviderKind::OpenRouter)
    } else if verb_eq(t, "custom") {
        Some(ProviderKind::CustomOpenAi)
    } else {
        None
    }
}

fn parse_preset(arg: &str) -> Option<SystemPreset> {
    let t = arg.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return (idx < SystemPreset::ALL.len()).then_some(SystemPreset::from_index(idx));
    }
    if verb_eq(t, "coding") || verb_eq(t, "coder") || verb_eq(t, "coding_agent") {
        Some(SystemPreset::CodingAgent)
    } else if verb_eq(t, "architect") || verb_eq(t, "arch") {
        Some(SystemPreset::Architect)
    } else if verb_eq(t, "translator") || verb_eq(t, "translate") {
        Some(SystemPreset::Translator)
    } else if verb_eq(t, "docs") || verb_eq(t, "docs_writer") || verb_eq(t, "writer") {
        Some(SystemPreset::DocsWriter)
    } else {
        None
    }
}

fn parse_agent_filter(arg: &str) -> Option<AgentFilter> {
    let t = arg.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return AgentFilter::ALL.get(idx).copied();
    }
    if verb_eq(t, "all") {
        Some(AgentFilter::All)
    } else if verb_eq(t, "installed") {
        Some(AgentFilter::Installed)
    } else if verb_eq(t, "cli") {
        Some(AgentFilter::Cli)
    } else if verb_eq(t, "desktop") || verb_eq(t, "gui") {
        Some(AgentFilter::Desktop)
    } else {
        None
    }
}

/// Execute a Semantic Control v3 command string against `HubState`.
pub fn execute_command(state: &mut HubState, raw: &str) -> (SemanticOutcome, SemanticSideEffect) {
    let (verb, rest) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    if verb_eq(verb, "tab") {
        let arg = rest.trim();
        let tab = if verb_eq(arg, "chat") || verb_eq(arg, "0") {
            Some(AppTab::Chat)
        } else if verb_eq(arg, "rag") || verb_eq(arg, "knowledge") || verb_eq(arg, "1") {
            Some(AppTab::Rag)
        } else if verb_eq(arg, "agents") || verb_eq(arg, "mcp") || verb_eq(arg, "2") {
            Some(AppTab::Agents)
        } else if verb_eq(arg, "providers") || verb_eq(arg, "byok") || verb_eq(arg, "3") {
            Some(AppTab::Providers)
        } else {
            None
        };
        let Some(t) = tab else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.switch_tab(t);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "provider") {
        let Some(kind) = parse_provider(rest) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.select_provider(kind);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "model") {
        let arg = unquote_arg(rest);
        if arg.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        if verb_eq(arg, "next") {
            state.cycle_active_model(1);
        } else if verb_eq(arg, "prev") {
            state.cycle_active_model(-1);
        } else {
            state.active_profile_mut().model = String::from(arg);
            state.set_status(format!("Model set to {arg}"), false);
        }
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "temp") || verb_eq(verb, "temperature") {
        let Some(next) = parse_temp_tenths(rest, state.temp_tenths) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.temp_tenths = next;
        state.set_status(
            format!(
                "Temperature set to {}.{}",
                state.temp_tenths / 10,
                state.temp_tenths % 10
            ),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "max_tokens") {
        return (apply_max_tokens_arg(state, rest), SemanticSideEffect::None);
    }

    if verb_eq(verb, "preset") {
        let Some(p) = parse_preset(rest) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.set_preset(p);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "rag.attach") {
        let arg = rest.trim();
        if arg.is_empty() || verb_eq(arg, "toggle") {
            state.attach_rag = !state.attach_rag;
        } else if let Some(on) = parse_bool_arg(arg) {
            state.attach_rag = on;
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.recompute_tokens();
        state.set_status(
            format!(
                "Attach Top-3 RAG Context: {}",
                if state.attach_rag { "ON" } else { "OFF" }
            ),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "mode") {
        let arg = rest.trim();
        if arg.is_empty() || verb_eq(arg, "toggle") {
            state.send_mode = match state.send_mode {
                SendMode::OfflineRag => SendMode::LiveApi,
                SendMode::LiveApi => SendMode::OfflineRag,
            };
        } else if verb_eq(arg, "offline") || verb_eq(arg, "rag") {
            state.send_mode = SendMode::OfflineRag;
        } else if verb_eq(arg, "live") || verb_eq(arg, "api") {
            state.send_mode = SendMode::LiveApi;
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.set_status(format!("Send mode: {}", state.send_mode.label()), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "chat.send") {
        let text = parse_kv_arg(rest, "text").unwrap_or_else(|| unquote_arg(rest));
        let sent = if text.is_empty() {
            state.send_offline_message(None)
        } else {
            state.send_offline_message(Some(text))
        };
        return (
            if sent {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            },
            SemanticSideEffect::None,
        );
    }

    if verb_eq(verb, "chat.send_live") {
        let text = parse_kv_arg(rest, "text").unwrap_or_else(|| unquote_arg(rest));
        if !text.is_empty() {
            state.chat_input = String::from(text);
            state.recompute_tokens();
        }
        return (SemanticOutcome::Ok, SemanticSideEffect::SendLive);
    }

    if verb_eq(verb, "chat.quick") {
        let Ok(idx) = rest.trim().parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        if idx >= 3 {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.send_offline_message(Some(quick_prompt_text(idx)));
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "chat.new") {
        state.new_chat();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "chat.clear") {
        state.clear_chat();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "chat.scroll") {
        return (handle_chat_scroll(state, rest), SemanticSideEffect::None);
    }

    if verb_eq(verb, "rag.search") {
        let q = parse_kv_arg(rest, "q").unwrap_or_else(|| unquote_arg(rest));
        state.rag_query = String::from(q);
        if state.rag_query.trim().is_empty() {
            state.rag_hits.clear();
            state.recompute_tokens();
        } else {
            state.run_rag_search();
        }
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "rag.index") {
        return (SemanticOutcome::Ok, SemanticSideEffect::IndexHome);
    }

    if verb_eq(verb, "rag.reset") {
        state.reset_rag_docs();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "rag.use_chat") {
        state.use_rag_query_in_chat();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "agent.filter") {
        let Some(f) = parse_agent_filter(rest) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.agent_filter = f;
        state.agent_page = 0;
        let filtered = state.filtered_agent_indices();
        if let Some(&first) = filtered.first() {
            state.selected_agent_idx = first;
        }
        state.set_status(
            format!("Agent filter: {} ({} matching)", f.label(), filtered.len()),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "agent.select") {
        let arg = unquote_arg(rest);
        if arg.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        if let Ok(idx) = arg.parse::<usize>() {
            let filtered = state.filtered_agent_indices();
            if let Some(&ag_idx) = filtered.get(idx) {
                state.selected_agent_idx = ag_idx;
                state.agent_page = idx / 6;
                return (SemanticOutcome::Ok, SemanticSideEffect::None);
            }
            return (SemanticOutcome::NotFound, SemanticSideEffect::None);
        }
        if let Some(pos) = state
            .agents
            .iter()
            .position(|a| a.id.eq_ignore_ascii_case(arg) || a.slug.eq_ignore_ascii_case(arg))
        {
            state.selected_agent_idx = pos;
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    if verb_eq(verb, "agent.rescan") {
        return (SemanticOutcome::Ok, SemanticSideEffect::RescanAgents);
    }

    if verb_eq(verb, "agent.launch") {
        return (SemanticOutcome::Ok, SemanticSideEffect::LaunchSelectedAgent);
    }

    if verb_eq(verb, "agent.copy_cmd") {
        return (SemanticOutcome::Ok, SemanticSideEffect::CopyAgentInstallCmd);
    }

    if verb_eq(verb, "mcp.select") {
        let arg = unquote_arg(rest);
        if arg.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        if let Ok(idx) = arg.parse::<usize>() {
            if idx < state.mcp_servers.len() {
                state.selected_mcp_idx = idx;
                return (SemanticOutcome::Ok, SemanticSideEffect::None);
            }
            return (SemanticOutcome::NotFound, SemanticSideEffect::None);
        }
        if let Some(pos) = state
            .mcp_servers
            .iter()
            .position(|s| s.id.eq_ignore_ascii_case(arg) || s.name.eq_ignore_ascii_case(arg))
        {
            state.selected_mcp_idx = pos;
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    if verb_eq(verb, "mcp.toggle") {
        if let Some(srv) = state.mcp_servers.get_mut(state.selected_mcp_idx) {
            srv.enabled = !srv.enabled;
            let msg = format!(
                "MCP server '{}' {}",
                srv.name,
                if srv.enabled { "enabled" } else { "disabled" }
            );
            state.set_status(msg, false);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        return (SemanticOutcome::NotFound, SemanticSideEffect::None);
    }

    if verb_eq(verb, "provider.url") {
        let url = parse_kv_arg(rest, "url").unwrap_or_else(|| unquote_arg(rest));
        if url.is_empty() || (!url.starts_with("http://") && !url.starts_with("https://")) {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.active_profile_mut().endpoint_url = String::from(url);
        state.set_status(format!("Provider URL updated: {url}"), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "provider.timeout") {
        return (apply_timeout_arg(state, rest), SemanticSideEffect::None);
    }

    if verb_eq(verb, "provider.tls") {
        let arg = rest.trim();
        let next = if arg.is_empty() || verb_eq(arg, "toggle") {
            !state.active_profile().verify_tls
        } else if let Some(b) = parse_bool_arg(arg) {
            b
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.active_profile_mut().verify_tls = next;
        state.set_status(
            format!("Verify TLS certificate: {}", if next { "ON" } else { "OFF" }),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "provider.clear_key") {
        state.clear_active_api_key();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "provider.test") {
        return (SemanticOutcome::Ok, SemanticSideEffect::TestEndpointLive);
    }

    if verb_eq(verb, "provider.reset") {
        state.reset_active_provider();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "save") {
        return (SemanticOutcome::Ok, SemanticSideEffect::SaveWorkspace);
    }

    if verb_eq(verb, "export") {
        let fmt = parse_kv_arg(rest, "fmt").unwrap_or_else(|| rest.trim());
        if verb_eq(fmt, "md") || verb_eq(fmt, "markdown") {
            return (SemanticOutcome::Ok, SemanticSideEffect::ExportMd);
        }
        if verb_eq(fmt, "pdf") {
            return (SemanticOutcome::Ok, SemanticSideEffect::ExportPdf);
        }
        if verb_eq(fmt, "json") {
            return (SemanticOutcome::Ok, SemanticSideEffect::ExportJson);
        }
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    if verb_eq(verb, "help") {
        state.set_status(
            format!(
                "AgentHub Commands ({}): tab, provider, model, temp, max_tokens, preset, rag.*, mode, chat.*, agent.*, mcp.*, provider.*, save, export, help, schema, status",
                COMMANDS.len()
            ),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "schema") {
        let lay = Layout::compute();
        let tree = build_semantic_tree(state, &lay);
        let js = schema_json(state, &lay);
        state.set_status(
            format!(
                "Schema v3: {} cmds, {} nodes ({}B, zero-leak)",
                COMMANDS.len(),
                tree.len(),
                js.len()
            ),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "status") {
        let prof = state.active_profile();
        let installed_agents = state.agents.iter().filter(|a| a.installed).count();
        state.set_status(
            format!(
                "AgentHub {} | tab={} prov={} ({}) key={} | rag={} docs/{} hits | agents={}/{} | mcp={}",
                env!("CARGO_PKG_VERSION"),
                state.tab.id(),
                state.active_provider.short_name(),
                prof.model,
                if prof.has_key() { KEY_MASK_DISPLAY } else { "none" },
                state.rag_docs.len(),
                state.rag_hits.len(),
                installed_agents,
                state.agents.len(),
                state.mcp_servers.iter().filter(|m| m.enabled).count(),
            ),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
}

/// Pure host-testable semantic action handler (convenience wrapper).
#[cfg(not(target_os = "none"))]
pub fn handle_semantic_act(
    state: &mut HubState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(state, node_id, action).0
}

/// Dispatch `OP_SEMANTIC_ACT` (supporting all 8 SemanticAction variants) and return
/// `(SemanticOutcome, SemanticSideEffect)`.
pub fn handle_semantic_act_with_effect(
    state: &mut HubState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    // 0. Reserved root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                execute_command(state, raw)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    // Global tabs & toolbar
    match node_id {
        NODE_TAB_CHAT => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.switch_tab(AppTab::Chat);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_TAB_RAG => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.switch_tab(AppTab::Rag);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_TAB_AGENTS => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.switch_tab(AppTab::Agents);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_TAB_PROVIDERS => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.switch_tab(AppTab::Providers);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_SAVE => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::SaveWorkspace),
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_EXPORT_MD => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::ExportMd),
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_EXPORT_PDF => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::ExportPdf),
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_EXPORT_JSON => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::ExportJson),
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        _ => {}
    }

    // Tab 1: Chat & Models
    if (NODE_CHAT_PROV_BASE..NODE_CHAT_PROV_BASE + 6).contains(&node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NODE_CHAT_PROV_BASE) as usize;
                state.select_provider(ProviderKind::from_index(idx));
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }
    if (NODE_PRESET_BASE..NODE_PRESET_BASE + 4).contains(&node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NODE_PRESET_BASE) as usize;
                state.set_preset(SystemPreset::from_index(idx));
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }
    if (NODE_QUICK_PROMPT_BASE..NODE_QUICK_PROMPT_BASE + 3).contains(&node_id) {
        return match action {
            SemanticAction::Invoke => {
                let idx = (node_id - NODE_QUICK_PROMPT_BASE) as usize;
                state.send_offline_message(Some(quick_prompt_text(idx)));
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    match node_id {
        NODE_BTN_MODEL_PREV => {
            state.cycle_active_model(-1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_MODEL_NEXT => {
            state.cycle_active_model(1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_LBL_TEMP_VAL => {
            return match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    if let Some(next) = parse_temp_tenths(arg, state.temp_tenths) {
                        state.temp_tenths = next;
                        state.set_status(
                            format!(
                                "Temperature set to {}.{}",
                                state.temp_tenths / 10,
                                state.temp_tenths % 10
                            ),
                            false,
                        );
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                    }
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_TEMP_DEC => {
            state.step_temp(-1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_TEMP_INC => {
            state.step_temp(1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_LBL_MAXTOK_VAL => {
            return match action {
                SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                    (apply_max_tokens_arg(state, arg), SemanticSideEffect::None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_MAXTOK_DEC => {
            state.step_max_tokens(false);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_MAXTOK_INC => {
            state.step_max_tokens(true);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_CHK_ATTACH_RAG | NODE_CHK_RAG_TAB_ATTACH => {
            return match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    state.attach_rag = !state.attach_rag;
                    state.recompute_tokens();
                    state.set_status(
                        format!(
                            "Attach Top-3 RAG Context: {}",
                            if state.attach_rag { "ON" } else { "OFF" }
                        ),
                        false,
                    );
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::SetValue(v) => {
                    if let Some(on) = parse_bool_arg(v) {
                        state.attach_rag = on;
                        state.recompute_tokens();
                        (SemanticOutcome::Ok, SemanticSideEffect::None)
                    } else {
                        (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                    }
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_MODE_TOGGLE => {
            state.send_mode = match state.send_mode {
                SendMode::OfflineRag => SendMode::LiveApi,
                SendMode::LiveApi => SendMode::OfflineRag,
            };
            state.set_status(format!("Send mode: {}", state.send_mode.label()), false);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_NEW_CHAT => {
            state.new_chat();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_CLEAR_CHAT => {
            state.clear_chat();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_CHAT_UP => {
            state.chat_scroll = state.chat_scroll.saturating_sub(1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_CHAT_DOWN => {
            if !state.messages.is_empty() {
                state.chat_scroll = (state.chat_scroll + 1).min(state.messages.len() - 1);
            }
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_DOC_CHAT_TRANSCRIPT => {
            return match action {
                SemanticAction::Scroll(arg) => {
                    (handle_chat_scroll(state, arg), SemanticSideEffect::None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_INPUT_CHAT_PROMPT => {
            return match action {
                SemanticAction::SetValue(v) => {
                    state.chat_input = String::from(v);
                    state.focus_field(FocusField::ChatInput);
                    state.recompute_tokens();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                    state.focus_field(FocusField::ChatInput);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_SEND_OFFLINE => {
            state.send_offline_message(None);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_SEND_LIVE => return (SemanticOutcome::Ok, SemanticSideEffect::SendLive),
        _ => {}
    }

    // Tab 2: Knowledge RAG
    if node_id == NODE_RAG_DOC_SCROLL {
        return match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let max_page = state.rag_docs.len().saturating_sub(1) / 6;
                let s = arg.trim();
                if verb_eq(s, "up") || verb_eq(s, "prev") {
                    state.rag_doc_page = state.rag_doc_page.saturating_sub(1);
                } else if verb_eq(s, "down") || verb_eq(s, "next") {
                    state.rag_doc_page = (state.rag_doc_page + 1).min(max_page);
                } else if verb_eq(s, "top") || verb_eq(s, "home") {
                    state.rag_doc_page = 0;
                } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
                    state.rag_doc_page = max_page;
                } else if let Some(v) =
                    parse_adjust_delta(s, state.rag_doc_page as i32, 1, 0, max_page as i32)
                {
                    state.rag_doc_page = v.max(0) as usize;
                } else {
                    return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
                }
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }
    if (NODE_RAG_DOC_BASE..NODE_RAG_DOC_BASE + 6).contains(&node_id) {
        let slot = (node_id - NODE_RAG_DOC_BASE) as usize;
        let idx = state.rag_doc_page * 6 + slot;
        if idx < state.rag_docs.len() {
            state.rag_selected_doc = idx;
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        return (SemanticOutcome::NotFound, SemanticSideEffect::None);
    }
    if (NODE_RAG_HIT_BASE..NODE_RAG_HIT_BASE + 3).contains(&node_id) {
        let slot = (node_id - NODE_RAG_HIT_BASE) as usize;
        if let Some(hit) = state.rag_hits.get(slot) {
            state.rag_selected_hit = slot;
            if hit.doc_idx < state.rag_docs.len() {
                state.rag_selected_doc = hit.doc_idx;
            }
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        return (SemanticOutcome::NotFound, SemanticSideEffect::None);
    }
    match node_id {
        NODE_BTN_RAG_INDEX => return (SemanticOutcome::Ok, SemanticSideEffect::IndexHome),
        NODE_BTN_RAG_RESET => {
            state.reset_rag_docs();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_RAG_DOC_PREV => {
            state.rag_doc_page = state.rag_doc_page.saturating_sub(1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_RAG_DOC_NEXT => {
            if (state.rag_doc_page + 1) * 6 < state.rag_docs.len() {
                state.rag_doc_page += 1;
            }
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_INPUT_RAG_QUERY => {
            return match action {
                SemanticAction::SetValue(v) => {
                    state.rag_query = String::from(v);
                    state.focus_field(FocusField::RagQuery);
                    state.run_rag_search();
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                    state.focus_field(FocusField::RagQuery);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_RAG_SEARCH => {
            state.run_rag_search();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_RAG_CLEAR => {
            state.rag_query.clear();
            state.rag_hits.clear();
            state.recompute_tokens();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_RAG_USE_CHAT => {
            state.use_rag_query_in_chat();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_DOC_RAG_INSPECTOR => {
            return match action {
                SemanticAction::Scroll(arg) => {
                    let s = arg.trim();
                    let max_h = state.rag_hits.len().saturating_sub(1);
                    if verb_eq(s, "up") {
                        state.rag_selected_hit = state.rag_selected_hit.saturating_sub(1);
                    } else if verb_eq(s, "down") {
                        state.rag_selected_hit = (state.rag_selected_hit + 1).min(max_h);
                    } else {
                        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
                    }
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        _ => {}
    }

    // Tab 3: Agents & MCP
    if node_id == NODE_AGENT_LIST_SCROLL {
        return match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let filtered = state.filtered_agent_indices();
                let max_page = filtered.len().saturating_sub(1) / 6;
                let s = arg.trim();
                if verb_eq(s, "up") || verb_eq(s, "prev") {
                    state.agent_page = state.agent_page.saturating_sub(1);
                } else if verb_eq(s, "down") || verb_eq(s, "next") {
                    state.agent_page = (state.agent_page + 1).min(max_page);
                } else if verb_eq(s, "top") || verb_eq(s, "home") {
                    state.agent_page = 0;
                } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
                    state.agent_page = max_page;
                } else if let Some(v) =
                    parse_adjust_delta(s, state.agent_page as i32, 1, 0, max_page as i32)
                {
                    state.agent_page = v.max(0) as usize;
                } else {
                    return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
                }
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }
    if node_id == NODE_MCP_LIST_SCROLL {
        return match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let max_idx = state.mcp_servers.len().saturating_sub(1);
                let s = arg.trim();
                if verb_eq(s, "up") || verb_eq(s, "prev") {
                    state.selected_mcp_idx = state.selected_mcp_idx.saturating_sub(1);
                } else if verb_eq(s, "down") || verb_eq(s, "next") {
                    state.selected_mcp_idx = (state.selected_mcp_idx + 1).min(max_idx);
                } else if verb_eq(s, "top") || verb_eq(s, "home") {
                    state.selected_mcp_idx = 0;
                } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
                    state.selected_mcp_idx = max_idx;
                } else if let Some(v) =
                    parse_adjust_delta(s, state.selected_mcp_idx as i32, 1, 0, max_idx as i32)
                {
                    state.selected_mcp_idx = v.max(0) as usize;
                } else {
                    return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
                }
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }
    if (NODE_AGENT_FILTER_BASE..NODE_AGENT_FILTER_BASE + 4).contains(&node_id) {
        let idx = (node_id - NODE_AGENT_FILTER_BASE) as usize;
        state.agent_filter = AgentFilter::ALL[idx];
        state.agent_page = 0;
        let filtered = state.filtered_agent_indices();
        if let Some(&first) = filtered.first() {
            state.selected_agent_idx = first;
        }
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }
    if (NODE_AGENT_ROW_BASE..NODE_AGENT_ROW_BASE + 6).contains(&node_id) {
        let slot = (node_id - NODE_AGENT_ROW_BASE) as usize;
        let filtered = state.filtered_agent_indices();
        if let Some(&ag_idx) = filtered.get(state.agent_page * 6 + slot) {
            state.selected_agent_idx = ag_idx;
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        return (SemanticOutcome::NotFound, SemanticSideEffect::None);
    }
    if (NODE_MCP_ROW_BASE..NODE_MCP_ROW_BASE + 5).contains(&node_id) {
        let idx = (node_id - NODE_MCP_ROW_BASE) as usize;
        if idx < state.mcp_servers.len() {
            state.selected_mcp_idx = idx;
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        return (SemanticOutcome::NotFound, SemanticSideEffect::None);
    }
    match node_id {
        NODE_BTN_AGENTS_RESCAN | NODE_BTN_MCP_PROBE => {
            return (SemanticOutcome::Ok, SemanticSideEffect::RescanAgents);
        }
        NODE_BTN_AGENT_PREV => {
            state.agent_page = state.agent_page.saturating_sub(1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_AGENT_NEXT => {
            let filtered = state.filtered_agent_indices();
            if (state.agent_page + 1) * 6 < filtered.len() {
                state.agent_page += 1;
            }
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_AGENT_LAUNCH => {
            return (SemanticOutcome::Ok, SemanticSideEffect::LaunchSelectedAgent);
        }
        NODE_BTN_AGENT_COPY_CMD => {
            return (SemanticOutcome::Ok, SemanticSideEffect::CopyAgentInstallCmd);
        }
        NODE_BTN_MCP_TOGGLE => {
            if let Some(srv) = state.mcp_servers.get_mut(state.selected_mcp_idx) {
                srv.enabled = !srv.enabled;
                let msg = format!(
                    "MCP server '{}' {}",
                    srv.name,
                    if srv.enabled { "enabled" } else { "disabled" }
                );
                state.set_status(msg, false);
                return (SemanticOutcome::Ok, SemanticSideEffect::None);
            }
            return (SemanticOutcome::NotFound, SemanticSideEffect::None);
        }
        NODE_DOC_MCP_INSPECTOR => {
            return match action {
                SemanticAction::Focus | SemanticAction::Scroll(_) => {
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        _ => {}
    }

    // Tab 4: Providers & Zero-Leak BYOK
    if node_id == NODE_PROV_LIST_SCROLL {
        return match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let cur = state.active_provider.index();
                let max_idx = ProviderKind::ALL.len() - 1;
                let s = arg.trim();
                let next = if verb_eq(s, "up") || verb_eq(s, "prev") {
                    cur.saturating_sub(1)
                } else if verb_eq(s, "down") || verb_eq(s, "next") {
                    (cur + 1).min(max_idx)
                } else if verb_eq(s, "top") || verb_eq(s, "home") {
                    0
                } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
                    max_idx
                } else if let Some(v) = parse_adjust_delta(s, cur as i32, 1, 0, max_idx as i32) {
                    v.max(0) as usize
                } else {
                    return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
                };
                state.select_provider(ProviderKind::from_index(next));
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }
    if (NODE_PROV_CARD_BASE..NODE_PROV_CARD_BASE + 6).contains(&node_id) {
        let idx = (node_id - NODE_PROV_CARD_BASE) as usize;
        state.select_provider(ProviderKind::from_index(idx));
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }
    match node_id {
        NODE_INPUT_PROV_URL => match action {
            SemanticAction::SetValue(v) => {
                state.active_profile_mut().endpoint_url = String::from(v.trim());
                state.focus_field(FocusField::ProviderUrl);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                state.focus_field(FocusField::ProviderUrl);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INPUT_PROV_MODEL => match action {
            SemanticAction::SetValue(v) => {
                state.active_profile_mut().model = String::from(v.trim());
                state.focus_field(FocusField::ProviderModel);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                state.focus_field(FocusField::ProviderModel);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_PROV_MODEL_CYCLE => {
            state.cycle_active_model(1);
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        }
        NODE_INPUT_PROV_API_KEY => match action {
            SemanticAction::SetValue(v) => {
                state.set_active_api_key(v);
                state.focus_field(FocusField::ProviderApiKey);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                state.focus_field(FocusField::ProviderApiKey);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_CLEAR_KEY => {
            state.clear_active_api_key();
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        }
        NODE_LBL_TIMEOUT_VAL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (apply_timeout_arg(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_TIMEOUT_DEC => {
            state.step_timeout(-1);
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        }
        NODE_BTN_TIMEOUT_INC => {
            state.step_timeout(1);
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        }
        NODE_CHK_VERIFY_TLS => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                let p = state.active_profile_mut();
                p.verify_tls = !p.verify_tls;
                let on = p.verify_tls;
                state.set_status(
                    format!("Verify TLS certificate: {}", if on { "ON" } else { "OFF" }),
                    false,
                );
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(v) => {
                if let Some(on) = parse_bool_arg(v) {
                    state.active_profile_mut().verify_tls = on;
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_TEST_ENDPOINT => (SemanticOutcome::Ok, SemanticSideEffect::TestEndpointLive),
        NODE_BTN_RESET_PROV => {
            state.reset_active_provider();
            (SemanticOutcome::Ok, SemanticSideEffect::None)
        }
        NODE_BTN_SAVE_REDACTED => (SemanticOutcome::Ok, SemanticSideEffect::SaveWorkspace),
        NODE_DOC_WIRE_PREVIEW => match action {
            SemanticAction::Focus | SemanticAction::Scroll(_) => {
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}
