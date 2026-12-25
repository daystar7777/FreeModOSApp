//! Cross-target OS-Native Semantic UI builder and `OP_SEMANTIC_ACT` router for AgentHub.
//!
//! CRITICAL SECURITY INVARIANT (ZERO-LEAK):
//! - NEVER publish ANY raw `ProviderProfile::api_key` characters in ANY `SemanticNode.label`
//!   or `SemanticNode.value` across ALL 4 tabs!
//! - `NODE_INPUT_PROV_API_KEY` MUST ALWAYS use `tree.password(...)` (`Role::Password` + `ST_SECRET`,
//!   empty value `""`).
//! - Total nodes per active tab strictly <= 96 (`app_semantic::MAX_NODES`), all rects in-bounds
//!   `900x600`, and union across all 4 tabs exposes 80+ unique labeled interactive controls.

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{quick_prompt_text, truncate_ellipsis, AppTab, FocusField, HubState, Layout};
use crate::model::{
    AgentFilter, ProviderKind, SendMode, SystemPreset, KEY_MASK_DISPLAY,
};

// ---------------------------------------------------------------------------
// Stable Semantic Node IDs (80+ unique interactive controls across 4 tabs)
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

// Tab 1: Chat & Models (20..49)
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

// Tab 2: Knowledge RAG (50..69)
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

// Tab 3: CLI & Desktop Agents + MCP Registry (70..99)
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

// Tab 4: Providers & Zero-Leak BYOK (100..119)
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

// Readouts & Status Nodes (120..135)
pub const NODE_STATUS_BAR: u32 = 120;
pub const NODE_LBL_TOKEN_EST: u32 = 121;
pub const NODE_LBL_MODEL_ACTIVE: u32 = 122;
pub const NODE_LBL_TEMP_VAL: u32 = 123;
pub const NODE_LBL_MAXTOK_VAL: u32 = 124;
pub const NODE_LBL_RAG_STATS: u32 = 125;
pub const NODE_LBL_SEC_SHIELD: u32 = 126;
pub const NODE_LBL_TIMEOUT_VAL: u32 = 127;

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

/// Build the bounded, zero-leak OS-Native Semantic Tree for the active tab.
pub fn build_semantic_tree(state: &HubState, lay: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();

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
    tree.button(NODE_BTN_EXPORT_JSON, lay.btn_exp_json, "Export Redacted JSON", true, false);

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

    tree.label_val(
        NODE_LBL_TEMP_VAL,
        lay.lbl_temp,
        "Temperature",
        &format!("{}.{}", state.temp_tenths / 10, state.temp_tenths % 10),
    );
    tree.button(NODE_BTN_TEMP_DEC, lay.btn_temp_dec, "Decrease Temperature", true, false);
    tree.button(NODE_BTN_TEMP_INC, lay.btn_temp_inc, "Increase Temperature", true, false);

    tree.label_val(
        NODE_LBL_MAXTOK_VAL,
        lay.lbl_maxtok,
        "Max Tokens",
        &format!("{}", state.max_tokens),
    );
    tree.button(NODE_BTN_MAXTOK_DEC, lay.btn_maxtok_dec, "Decrease Max Tokens", true, false);
    tree.button(NODE_BTN_MAXTOK_INC, lay.btn_maxtok_inc, "Increase Max Tokens", true, false);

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
            &format!("Quick Prompt {}: {}", i + 1, truncate_ellipsis(quick_prompt_text(i), 36)),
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
    tree.button(NODE_BTN_SEND_OFFLINE, lay.btn_send_offline, "Send Offline RAG", true, false);
    tree.button(NODE_BTN_SEND_LIVE, lay.btn_send_live, "Send Live API", true, false);
}

fn build_rag_nodes(tree: &mut SemanticTree, state: &HubState, lay: &Layout) {
    tree.button(NODE_BTN_RAG_INDEX, lay.btn_rag_index, "Index /home Documents", true, false);
    tree.button(NODE_BTN_RAG_RESET, lay.btn_rag_reset, "Reset Built-in Docs", true, false);
    tree.checkbox(
        NODE_CHK_RAG_TAB_ATTACH,
        lay.chk_rag_tab_attach,
        "Attach Top-3 RAG Context",
        state.attach_rag,
        true,
    );

    let start = state.rag_doc_page * 6;
    for i in 0..6 {
        let idx = start + i;
        if let Some(doc) = state.rag_docs.get(idx) {
            tree.list_item(
                NODE_RAG_DOC_BASE + i as u32,
                lay.rag_doc_rows[i],
                &format!("RAG Doc: {}", truncate_ellipsis(&doc.title, 44)),
                &format!("{} ({} chunks)", doc.path, doc.chunk_count),
                state.rag_selected_doc == idx,
            );
        } else {
            tree.list_item(
                NODE_RAG_DOC_BASE + i as u32,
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
    for i in 0..6 {
        if let Some(&ag_idx) = indices.get(start + i) {
            let ag = &state.agents[ag_idx];
            let st_txt = if ag.installed {
                format!("Installed: {}", ag.resolved_path)
            } else {
                format!("Available: {}", ag.install_cmd())
            };
            tree.list_item(
                NODE_AGENT_ROW_BASE + i as u32,
                lay.agent_rows[i],
                &format!("Agent {} [{}]", ag.name, ag.kind.badge()),
                &st_txt,
                state.selected_agent_idx == ag_idx,
            );
        } else {
            tree.list_item(
                NODE_AGENT_ROW_BASE + i as u32,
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

    tree.button(NODE_BTN_MCP_PROBE, lay.btn_mcp_probe, "Probe MCP Tools", true, false);
    for (i, srv) in state.mcp_servers.iter().enumerate().take(5) {
        tree.list_item(
            NODE_MCP_ROW_BASE + i as u32,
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
    for (i, kind) in ProviderKind::ALL.iter().enumerate() {
        let p = &state.profiles[i];
        let badge = if p.has_key() {
            KEY_MASK_DISPLAY
        } else if !kind.requires_key() {
            "Local"
        } else {
            "No Key"
        };
        tree.list_item(
            NODE_PROV_CARD_BASE + i as u32,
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

    tree.label_val(
        NODE_LBL_TIMEOUT_VAL,
        lay.lbl_prov_timeout,
        "HTTP Timeout",
        &format!("{}s", prof.timeout_sec),
    );
    tree.button(NODE_BTN_TIMEOUT_DEC, lay.btn_timeout_dec, "Decrease Timeout", true, false);
    tree.button(NODE_BTN_TIMEOUT_INC, lay.btn_timeout_inc, "Increase Timeout", true, false);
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

/// Pure host-testable semantic action handler (convenience wrapper).
#[cfg(not(target_os = "none"))]
pub fn handle_semantic_act(
    state: &mut HubState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(state, node_id, action).0
}

/// Dispatch `OP_SEMANTIC_ACT` and return `(SemanticOutcome, SemanticSideEffect)`.
pub fn handle_semantic_act_with_effect(
    state: &mut HubState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    // Global tabs & toolbar
    match node_id {
        NODE_TAB_CHAT => {
            state.switch_tab(AppTab::Chat);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_TAB_RAG => {
            state.switch_tab(AppTab::Rag);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_TAB_AGENTS => {
            state.switch_tab(AppTab::Agents);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_TAB_PROVIDERS => {
            state.switch_tab(AppTab::Providers);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_SAVE => return (SemanticOutcome::Ok, SemanticSideEffect::SaveWorkspace),
        NODE_BTN_EXPORT_MD => return (SemanticOutcome::Ok, SemanticSideEffect::ExportMd),
        NODE_BTN_EXPORT_PDF => return (SemanticOutcome::Ok, SemanticSideEffect::ExportPdf),
        NODE_BTN_EXPORT_JSON => return (SemanticOutcome::Ok, SemanticSideEffect::ExportJson),
        _ => {}
    }

    // Tab 1: Chat & Models
    if (NODE_CHAT_PROV_BASE..NODE_CHAT_PROV_BASE + 6).contains(&node_id) {
        let idx = (node_id - NODE_CHAT_PROV_BASE) as usize;
        state.select_provider(ProviderKind::from_index(idx));
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }
    if (NODE_PRESET_BASE..NODE_PRESET_BASE + 4).contains(&node_id) {
        let idx = (node_id - NODE_PRESET_BASE) as usize;
        state.set_preset(SystemPreset::from_index(idx));
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }
    if (NODE_QUICK_PROMPT_BASE..NODE_QUICK_PROMPT_BASE + 3).contains(&node_id) {
        let idx = (node_id - NODE_QUICK_PROMPT_BASE) as usize;
        state.send_offline_message(Some(quick_prompt_text(idx)));
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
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
        NODE_BTN_TEMP_DEC => {
            state.step_temp(-1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_TEMP_INC => {
            state.step_temp(1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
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
            state.attach_rag = !state.attach_rag;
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
        NODE_INPUT_CHAT_PROMPT => {
            match action {
                SemanticAction::SetValue(v) => {
                    state.chat_input = String::from(v);
                    state.focus_field(FocusField::ChatInput);
                    state.recompute_tokens();
                }
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                    state.focus_field(FocusField::ChatInput);
                }
                SemanticAction::Toggle => return (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_SEND_OFFLINE => {
            state.send_offline_message(None);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_SEND_LIVE => return (SemanticOutcome::Ok, SemanticSideEffect::SendLive),
        _ => {}
    }

    // Tab 2: Knowledge RAG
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
            match action {
                SemanticAction::SetValue(v) => {
                    state.rag_query = String::from(v);
                    state.focus_field(FocusField::RagQuery);
                    state.run_rag_search();
                }
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                    state.focus_field(FocusField::RagQuery);
                }
                SemanticAction::Toggle => return (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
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
        _ => {}
    }

    // Tab 3: Agents & MCP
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
        _ => {}
    }

    // Tab 4: Providers & Zero-Leak BYOK
    if (NODE_PROV_CARD_BASE..NODE_PROV_CARD_BASE + 6).contains(&node_id) {
        let idx = (node_id - NODE_PROV_CARD_BASE) as usize;
        state.select_provider(ProviderKind::from_index(idx));
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }
    match node_id {
        NODE_INPUT_PROV_URL => {
            match action {
                SemanticAction::SetValue(v) => {
                    state.active_profile_mut().endpoint_url = String::from(v.trim());
                    state.focus_field(FocusField::ProviderUrl);
                }
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                    state.focus_field(FocusField::ProviderUrl);
                }
                SemanticAction::Toggle => return (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_INPUT_PROV_MODEL => {
            match action {
                SemanticAction::SetValue(v) => {
                    state.active_profile_mut().model = String::from(v.trim());
                    state.focus_field(FocusField::ProviderModel);
                }
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                    state.focus_field(FocusField::ProviderModel);
                }
                SemanticAction::Toggle => return (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_PROV_MODEL_CYCLE => {
            state.cycle_active_model(1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_INPUT_PROV_API_KEY => {
            match action {
                SemanticAction::SetValue(v) => {
                    state.set_active_api_key(v);
                    state.focus_field(FocusField::ProviderApiKey);
                }
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                    state.focus_field(FocusField::ProviderApiKey);
                }
                SemanticAction::Toggle => return (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_CLEAR_KEY => {
            state.clear_active_api_key();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_TIMEOUT_DEC => {
            state.step_timeout(-1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_TIMEOUT_INC => {
            state.step_timeout(1);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_CHK_VERIFY_TLS => {
            let p = state.active_profile_mut();
            p.verify_tls = !p.verify_tls;
            let on = p.verify_tls;
            state.set_status(
                format!("Verify TLS certificate: {}", if on { "ON" } else { "OFF" }),
                false,
            );
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_TEST_ENDPOINT => return (SemanticOutcome::Ok, SemanticSideEffect::TestEndpointLive),
        NODE_BTN_RESET_PROV => {
            state.reset_active_provider();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        NODE_BTN_SAVE_REDACTED => return (SemanticOutcome::Ok, SemanticSideEffect::SaveWorkspace),
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}
