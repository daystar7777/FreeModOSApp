//! AgentHub application state, deterministic 900x600 layout, hit-testing,
//! agent installation discovery, MCP probing, and persistence helpers.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;
use studio_io::FsBackend;

/// Cross-target monotonic/wall timestamp in milliseconds (pure integer, zero float).
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

use crate::formats::{
    export_chat_markdown, export_chat_pdf, export_workspace_json, import_workspace_json,
};
use crate::model::{
    AgentEntry, AgentFilter, AgentKind, ChatMessage, McpServerEntry, MsgRole, ProviderKind,
    ProviderProfile, RagChunk, RagDoc, RagHit, SendMode, SystemPreset, KEY_MASK_DISPLAY,
    QUICK_PROMPTS,
};
use crate::protocol::{
    build_provider_request_json, estimate_conversation_tokens, generate_offline_reply,
};
use crate::rag::{
    build_chunks, format_rag_context_block, index_home_directory, preloaded_docs, search_bm25,
};

pub const WIN_W: u32 = 900;
pub const WIN_H: u32 = 600;
pub const WIN_X: i32 = 60;
pub const WIN_Y: i32 = 44;

pub const BODY_TOP: i32 = 66;
pub const BODY_BOT: i32 = 572;

pub const APPDATA_WORKSPACE_PATH: &str = "/home/.appdata/agenthub/workspace.agent.json";
pub const EXPORT_MD_PATH: &str = "/home/chat.md";
pub const EXPORT_PDF_PATH: &str = "/home/chat.pdf";
pub const EXPORT_JSON_PATH: &str = "/home/workspace.agent.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab {
    Chat,
    Rag,
    Agents,
    Providers,
}

impl AppTab {
    pub const ALL: [Self; 4] = [Self::Chat, Self::Rag, Self::Agents, Self::Providers];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Rag => "rag",
            Self::Agents => "agents",
            Self::Providers => "providers",
        }
    }

    pub fn from_id(s: &str) -> Option<Self> {
        match s {
            "chat" => Some(Self::Chat),
            "rag" => Some(Self::Rag),
            "agents" => Some(Self::Agents),
            "providers" => Some(Self::Providers),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat & Models",
            Self::Rag => "Knowledge RAG",
            Self::Agents => "Agents & MCP",
            Self::Providers => "Providers BYOK",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    ChatInput,
    RagQuery,
    ProviderUrl,
    ProviderModel,
    ProviderApiKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tab(AppTab),
    SaveWorkspace,
    ExportMd,
    ExportPdf,
    ExportJson,

    // Tab 1: Chat & Models
    ChatProvider(usize),
    ModelPrev,
    ModelNext,
    TempDec,
    TempInc,
    MaxTokDec,
    MaxTokInc,
    Preset(usize),
    ToggleAttachRag,
    ToggleSendMode,
    NewChat,
    ClearChat,
    ChatScrollUp,
    ChatScrollDown,
    QuickPrompt(usize),
    SendOffline,
    SendLive,

    // Tab 2: Knowledge RAG
    RagIndexHome,
    RagResetDocs,
    RagDocRow(usize),
    RagDocPrev,
    RagDocNext,
    RagSearch,
    RagClearQuery,
    RagHitRow(usize),
    RagUseInChat,

    // Tab 3: Agents & MCP
    AgentFilter(usize),
    AgentsRescan,
    AgentRow(usize),
    AgentPagePrev,
    AgentPageNext,
    AgentLaunch,
    AgentCopyCmd,
    McpProbe,
    McpRow(usize),
    McpToggle,

    // Tab 4: Providers & Zero-Leak BYOK
    ProvCard(usize),
    ProvModelCycle,
    ClearApiKey,
    TimeoutDec,
    TimeoutInc,
    ToggleVerifyTls,
    TestEndpoint,
    ResetProvider,
    SaveRedactedConfig,

    Input(FocusField),
}

/// Launch instruction computed for the selected agent (executed on bare-metal via `uitk::spawn_gui_app_in`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub agent_name: String,
    pub exec_path: String,
    pub args: String,
    pub cwd: String,
    pub is_install_fallback: bool,
    pub install_cmd: String,
}

pub struct HubState {
    pub tab: AppTab,
    pub focus: FocusField,
    pub cursor: usize,

    // Providers & parameters
    pub active_provider: ProviderKind,
    pub profiles: [ProviderProfile; 6],
    pub preset: SystemPreset,
    pub temp_tenths: i32, // 0..=20 => 0.0..=2.0
    pub max_tokens: u32,
    pub send_mode: SendMode,

    // Chat state
    pub messages: Vec<ChatMessage>,
    pub chat_input: String,
    pub chat_scroll: usize,
    pub estimated_tokens: usize,

    // Knowledge RAG state
    pub attach_rag: bool,
    pub rag_docs: Vec<RagDoc>,
    pub rag_chunks: Vec<RagChunk>,
    pub rag_query: String,
    pub rag_hits: Vec<RagHit>,
    pub rag_selected_doc: usize,
    pub rag_doc_page: usize,
    pub rag_selected_hit: usize,

    // Agents & MCP state
    pub agents: Vec<AgentEntry>,
    pub agent_filter: AgentFilter,
    pub agent_page: usize,
    pub selected_agent_idx: usize,
    pub mcp_servers: Vec<McpServerEntry>,
    pub selected_mcp_idx: usize,

    // UI Status (GUARANTEED NEVER TO CONTAIN ANY API KEY)
    pub status: String,
    pub status_is_err: bool,
    pub last_live_summary: String,
    pub sem_log: SemanticLogger,
}

impl HubState {
    pub fn new() -> Self {
        let profiles = [
            ProviderProfile::default_for(ProviderKind::OllamaLocal),
            ProviderProfile::default_for(ProviderKind::OpenAi),
            ProviderProfile::default_for(ProviderKind::Anthropic),
            ProviderProfile::default_for(ProviderKind::Gemini),
            ProviderProfile::default_for(ProviderKind::OpenRouter),
            ProviderProfile::default_for(ProviderKind::CustomOpenAi),
        ];

        let mut rag_docs = preloaded_docs();
        let rag_chunks = build_chunks(&mut rag_docs);
        let initial_query = String::from("FreeModOS semantic BYOK");
        let rag_hits = search_bm25(&rag_chunks, &initial_query, 3);

        let messages = alloc::vec![
            ChatMessage {
                role: MsgRole::User,
                content: String::from(
                    "안녕하세요! FreeModOS AgentHub에서 로컬 RAG와 Zero-Leak BYOK 보안을 요약해 주세요.",
                ),
                provider_tag: String::from("Ollama"),
                model_tag: String::from("qwen2.5-coder:7b"),
                citations: Vec::new(),
                is_live: false,
            },
            ChatMessage {
                role: MsgRole::Assistant,
                content: String::from(
                    "AgentHub is ready in Offline RAG mode (and Live API on explicit Send Live click).\n\
                    - Local BM25 RAG indexes /home (.md/.txt/.rs/.json) + 3 built-in docs with [source:path] citations.\n\
                    - Zero-Leak BYOK masks API keys as ********, uses Role::Password + ST_SECRET, and never writes keys to exports.\n\
                    - Agents & MCP tab auto-detects 12 CLI/Desktop AI agents under /home/apps-upstream & /home/apps.",
                ),
                provider_tag: String::from("Ollama"),
                model_tag: String::from("qwen2.5-coder:7b"),
                citations: alloc::vec![
                    String::from("[source:/home/docs/freemodos_architecture.md]"),
                    String::from("[source:/home/docs/mcp_and_byok_security.md]"),
                ],
                is_live: false,
            },
        ];

        let agents = AgentEntry::catalog();
        let mcp_servers = McpServerEntry::defaults();
        let mut sem_log = SemanticLogger::new("agenthub");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "agenthub",
            &format!(
                "providers=6 rag_docs={} agents={} mcp={}",
                rag_docs.len(),
                agents.len(),
                mcp_servers.len()
            ),
        );

        let mut st = Self {
            tab: AppTab::Chat,
            focus: FocusField::ChatInput,
            cursor: 0,
            active_provider: ProviderKind::OllamaLocal,
            profiles,
            preset: SystemPreset::CodingAgent,
            temp_tenths: 7,
            max_tokens: 1024,
            send_mode: SendMode::OfflineRag,
            messages,
            chat_input: String::new(),
            chat_scroll: 0,
            estimated_tokens: 0,
            attach_rag: true,
            rag_docs,
            rag_chunks,
            rag_query: initial_query,
            rag_hits,
            rag_selected_doc: 0,
            rag_doc_page: 0,
            rag_selected_hit: 0,
            agents,
            agent_filter: AgentFilter::All,
            agent_page: 0,
            selected_agent_idx: 0,
            mcp_servers,
            selected_mcp_idx: 0,
            status: String::from("Ready — Offline RAG active | 6 providers | Zero-Leak BYOK"),
            status_is_err: false,
            last_live_summary: String::from("Live HTTP: idle (Send Live)"),
            sem_log,
        };
        st.recompute_tokens();
        st
    }

    pub fn active_profile(&self) -> &ProviderProfile {
        &self.profiles[self.active_provider.index()]
    }

    pub fn active_profile_mut(&mut self) -> &mut ProviderProfile {
        &mut self.profiles[self.active_provider.index()]
    }

    pub fn set_status(&mut self, msg: String, is_err: bool) {
        // Defense-in-depth: strip any accidentally matching configured key from status text
        let mut safe = msg;
        for p in &self.profiles {
            if !p.api_key.is_empty() && safe.contains(p.api_key.as_str()) {
                safe = safe.replace(p.api_key.as_str(), KEY_MASK_DISPLAY);
            }
        }
        self.status = safe;
        self.status_is_err = is_err;
    }

    pub fn switch_tab(&mut self, tab: AppTab) {
        self.tab = tab;
        self.focus = match tab {
            AppTab::Chat => FocusField::ChatInput,
            AppTab::Rag => FocusField::RagQuery,
            AppTab::Agents => FocusField::None,
            AppTab::Providers => FocusField::ProviderUrl,
        };
        self.cursor = self.active_field_char_len();
    }

    pub fn select_provider(&mut self, kind: ProviderKind) {
        self.active_provider = kind;
        let name = kind.name();
        let model = self.active_profile().model.clone();
        self.set_status(format!("Provider: {name} ({model})"), false);
        self.recompute_tokens();
    }

    pub fn cycle_active_model(&mut self, delta: isize) {
        self.active_profile_mut().cycle_model(delta);
        let model = self.active_profile().model.clone();
        self.set_status(format!("Model selected: {model}"), false);
    }

    pub fn step_temp(&mut self, delta: i32) {
        self.temp_tenths = (self.temp_tenths + delta).clamp(0, 20);
        self.set_status(
            format!(
                "Temperature set to {}.{}",
                self.temp_tenths / 10,
                self.temp_tenths % 10
            ),
            false,
        );
    }

    pub fn step_max_tokens(&mut self, up: bool) {
        const STEPS: [u32; 6] = [256, 512, 1024, 2048, 4096, 8192];
        let pos = STEPS
            .iter()
            .position(|&v| v >= self.max_tokens)
            .unwrap_or(STEPS.len() - 1);
        let next = if up {
            (pos + 1).min(STEPS.len() - 1)
        } else {
            pos.saturating_sub(1)
        };
        self.max_tokens = STEPS[next];
        self.set_status(format!("Max tokens set to {}", self.max_tokens), false);
    }

    pub fn step_timeout(&mut self, delta: i16) {
        let p = self.active_profile_mut();
        let cur = p.timeout_sec as i16;
        p.timeout_sec = (cur + delta).clamp(2, 15) as u16;
        let t = p.timeout_sec;
        self.set_status(format!("HTTP timeout set to {t}s"), false);
    }

    pub fn set_preset(&mut self, preset: SystemPreset) {
        self.preset = preset;
        self.recompute_tokens();
        self.set_status(format!("System preset: {}", preset.name()), false);
    }

    pub fn set_active_api_key(&mut self, key: &str) {
        self.active_profile_mut().set_api_key(key);
        let set_state = if self.active_profile().has_key() {
            format!("configured ({KEY_MASK_DISPLAY})")
        } else {
            String::from("empty")
        };
        // NEVER echo key bytes in status!
        self.set_status(
            format!("{} API key {set_state}", self.active_provider.name()),
            false,
        );
    }

    pub fn clear_active_api_key(&mut self) {
        self.active_profile_mut().clear_api_key();
        self.set_status(
            format!(
                "{} API key cleared & volatile-zeroized",
                self.active_provider.name()
            ),
            false,
        );
    }

    pub fn reset_active_provider(&mut self) {
        let kind = self.active_provider;
        self.profiles[kind.index()] = ProviderProfile::default_for(kind);
        self.set_status(format!("{} reset to defaults (key zeroized)", kind.name()), false);
    }

    pub fn recompute_tokens(&mut self) {
        let rag_ctx = if self.attach_rag {
            format_rag_context_block(&self.rag_hits)
        } else {
            String::new()
        };
        self.estimated_tokens = estimate_conversation_tokens(
            self.preset,
            &rag_ctx,
            &self.messages,
            &self.chat_input,
        );
    }

    pub fn new_chat(&mut self) {
        self.messages.clear();
        self.chat_scroll = 0;
        self.chat_input.clear();
        self.cursor = 0;
        self.recompute_tokens();
        self.set_status(String::from("Started new chat session"), false);
    }

    pub fn clear_chat(&mut self) {
        self.messages.clear();
        self.chat_scroll = 0;
        self.recompute_tokens();
        self.set_status(String::from("Cleared conversation messages"), false);
    }

    /// Execute an instant Offline RAG / Simulated Assistant turn.
    pub fn send_offline_message(&mut self, override_text: Option<&str>) -> bool {
        let text = match override_text {
            Some(t) => String::from(t.trim()),
            None => String::from(self.chat_input.trim()),
        };
        if text.is_empty() {
            self.set_status(String::from("Enter a prompt before sending"), true);
            return false;
        }
        let prov_tag = String::from(self.active_provider.short_name());
        let model_tag = self.active_profile().model.clone();

        // Update RAG hits automatically for this user prompt if RAG is attached
        if self.attach_rag {
            self.rag_hits = search_bm25(&self.rag_chunks, &text, 3);
            if self.rag_hits.is_empty() && !self.rag_chunks.is_empty() {
                // Keep a helpful default retrieval fallback when query uses words not in index
                self.rag_hits = search_bm25(&self.rag_chunks, "FreeModOS", 3);
            }
        }

        self.messages.push(ChatMessage {
            role: MsgRole::User,
            content: text.clone(),
            provider_tag: prov_tag.clone(),
            model_tag: model_tag.clone(),
            citations: Vec::new(),
            is_live: false,
        });

        let (reply, citations) = generate_offline_reply(
            &text,
            self.preset,
            self.active_profile(),
            &self.rag_hits,
            self.attach_rag,
        );
        self.messages.push(ChatMessage {
            role: MsgRole::Assistant,
            content: reply,
            provider_tag: prov_tag,
            model_tag,
            citations: citations.clone(),
            is_live: false,
        });

        if override_text.is_none() {
            self.chat_input.clear();
            self.cursor = 0;
        }
        self.chat_scroll = self.messages.len().saturating_sub(1);
        self.recompute_tokens();
        self.set_status(
            format!(
                "Offline RAG reply ready ({} citations, ~{} tok)",
                citations.len(),
                self.estimated_tokens
            ),
            false,
        );
        true
    }

    /// Prepare the user turn + provider-formatted JSON payload for a Live HTTP/HTTPS API send.
    /// Does NOT touch the network itself so pure logic remains 100% host-testable.
    pub fn prepare_live_request(&mut self) -> Result<(String, Vec<String>), String> {
        let text = self.chat_input.trim();
        let prompt = if text.is_empty() {
            // Allow re-sending latest user prompt or default ping if draft is empty
            self.messages
                .iter()
                .rev()
                .find(|m| m.role == MsgRole::User)
                .map(|m| m.content.clone())
                .unwrap_or_else(|| String::from("Summarize FreeModOS AgentHub capabilities."))
        } else {
            String::from(text)
        };

        let prof = self.active_profile();
        if prof.kind.requires_key() && !prof.has_key() {
            return Err(format!(
                "{} requires an API key in Providers tab (or use Offline RAG mode)",
                prof.kind.name()
            ));
        }

        let mut citations = Vec::new();
        if self.attach_rag {
            self.rag_hits = search_bm25(&self.rag_chunks, &prompt, 3);
            for h in &self.rag_hits {
                if !citations.contains(&h.citation) {
                    citations.push(h.citation.clone());
                }
            }
        }

        let prov_tag = String::from(self.active_provider.short_name());
        let model_tag = self.active_profile().model.clone();
        if !text.is_empty() {
            self.messages.push(ChatMessage {
                role: MsgRole::User,
                content: prompt,
                provider_tag: prov_tag,
                model_tag,
                citations: Vec::new(),
                is_live: true,
            });
            self.chat_input.clear();
            self.cursor = 0;
        }

        let json_body = build_provider_request_json(
            self.active_profile(),
            self.preset,
            &self.messages,
            &self.rag_hits,
            self.attach_rag,
            self.temp_tenths,
            self.max_tokens,
        );
        self.recompute_tokens();
        Ok((json_body, citations))
    }

    pub fn push_live_reply(&mut self, reply_text: String, citations: Vec<String>, status_code: u16, rtt_ms: u32) {
        let prov_tag = String::from(self.active_provider.short_name());
        let model_tag = self.active_profile().model.clone();
        self.messages.push(ChatMessage {
            role: MsgRole::Assistant,
            content: reply_text,
            provider_tag: prov_tag,
            model_tag,
            citations,
            is_live: true,
        });
        self.chat_scroll = self.messages.len().saturating_sub(1);
        self.recompute_tokens();
        self.last_live_summary = format!("HTTP {status_code} ({rtt_ms} ms)");
        self.set_status(
            format!("Live API HTTP {status_code} in {rtt_ms} ms (~{} tok)", self.estimated_tokens),
            false,
        );
    }

    // ---------------- Knowledge RAG Operations ----------------

    pub fn index_home_fs<F: FsBackend>(&mut self, fs: &F) -> usize {
        let added = index_home_directory(fs, &mut self.rag_docs);
        self.rag_chunks = build_chunks(&mut self.rag_docs);
        self.rag_selected_doc = self.rag_selected_doc.min(self.rag_docs.len().saturating_sub(1));
        self.rag_doc_page = 0;
        self.run_rag_search();
        self.recompute_tokens();
        self.set_status(
            format!(
                "Indexed /home: +{added} files ({} docs, {} chunks)",
                self.rag_docs.len(),
                self.rag_chunks.len()
            ),
            false,
        );
        added
    }

    pub fn reset_rag_docs(&mut self) {
        self.rag_docs = preloaded_docs();
        self.rag_chunks = build_chunks(&mut self.rag_docs);
        self.rag_selected_doc = 0;
        self.rag_doc_page = 0;
        self.run_rag_search();
        self.recompute_tokens();
        self.set_status(
            format!(
                "Reset RAG index to {} built-in docs ({} chunks)",
                self.rag_docs.len(),
                self.rag_chunks.len()
            ),
            false,
        );
    }

    pub fn run_rag_search(&mut self) {
        let q = self.rag_query.trim();
        if q.is_empty() {
            self.rag_hits.clear();
            self.rag_selected_hit = 0;
            self.recompute_tokens();
            return;
        }
        self.rag_hits = search_bm25(&self.rag_chunks, q, 3);
        self.rag_selected_hit = 0;
        self.recompute_tokens();
        self.set_status(
            format!("RAG BM25 search found {} hits", self.rag_hits.len()),
            false,
        );
    }

    pub fn use_rag_query_in_chat(&mut self) {
        self.attach_rag = true;
        if !self.rag_query.trim().is_empty() {
            self.chat_input = self.rag_query.clone();
        }
        self.switch_tab(AppTab::Chat);
        self.recompute_tokens();
        self.set_status(
            format!(
                "Attached top-{} RAG context to Chat composer",
                self.rag_hits.len().min(3)
            ),
            false,
        );
    }

    // ---------------- Agent Discovery & MCP Probing ----------------

    /// Auto-detect installed CLI & Desktop AI agents in `/home/apps-upstream/` and `/home/apps/`
    /// plus probe local MCP server endpoints via `FsBackend`.
    pub fn scan_agents_and_mcp<F: FsBackend>(&mut self, fs: &F) -> usize {
        let upstream_dirs = fs.list_dir("/home/apps-upstream").unwrap_or_default();
        let app_dirs = fs.list_dir("/home/apps").unwrap_or_default();

        let mut installed_count = 0usize;
        for ag in &mut self.agents {
            ag.installed = false;
            ag.resolved_path.clear();
            ag.resolved_cwd = String::from("/home");

            // 1. Probe `/home/apps-upstream/<slug>` (or `up-<slug>`)
            let up_match = upstream_dirs.iter().find(|d| {
                d.name.eq_ignore_ascii_case(ag.slug)
                    || d.name.eq_ignore_ascii_case(ag.pkg_name)
                    || d.name.eq_ignore_ascii_case(ag.id)
            });
            if let Some(dir_ent) = up_match {
                let base = format!("/home/apps-upstream/{}", dir_ent.name);
                if dir_ent.is_dir {
                    ag.installed = true;
                    ag.resolved_cwd = base.clone();
                    ag.resolved_path = probe_agent_binary(fs, &base, ag.default_bin, ag.kind);
                } else {
                    ag.installed = true;
                    ag.resolved_cwd = String::from("/home/apps-upstream");
                    ag.resolved_path = base;
                }
            }

            // 2. Probe `/home/apps/<id>` or `/home/apps/<pkg_name>`
            if !ag.installed {
                let app_match = app_dirs.iter().find(|d| {
                    d.name.eq_ignore_ascii_case(ag.id)
                        || d.name.eq_ignore_ascii_case(ag.pkg_name)
                        || d.name.eq_ignore_ascii_case(ag.slug)
                });
                if let Some(dir_ent) = app_match {
                    let base = format!("/home/apps/{}", dir_ent.name);
                    if dir_ent.is_dir {
                        ag.installed = true;
                        ag.resolved_cwd = base.clone();
                        ag.resolved_path = probe_agent_binary(fs, &base, ag.default_bin, ag.kind);
                    } else {
                        ag.installed = true;
                        ag.resolved_cwd = String::from("/home/apps");
                        ag.resolved_path = base;
                    }
                }
            }

            if ag.installed {
                installed_count += 1;
            }
        }

        // Probe MCP server availability
        for srv in &mut self.mcp_servers {
            srv.detected = match srv.id {
                "fmos-bus" | "filesystem" | "agenthub-rag" => true,
                "mdok-mcp" => {
                    fs.read_file("/home/apps/mdok/app/mdok-mcp.exe", 4).is_ok()
                        || app_dirs.iter().any(|d| d.name.eq_ignore_ascii_case("mdok"))
                }
                "upget-bridge" => !upstream_dirs.is_empty() || installed_count > 0,
                _ => false,
            };
        }

        self.set_status(
            format!(
                "Detected {installed_count}/{} AI agents in /home/apps-upstream & /home/apps",
                self.agents.len()
            ),
            false,
        );
        installed_count
    }

    pub fn filtered_agent_indices(&self) -> Vec<usize> {
        self.agents
            .iter()
            .enumerate()
            .filter(|(_, a)| match self.agent_filter {
                AgentFilter::All => true,
                AgentFilter::Installed => a.installed,
                AgentFilter::Cli => a.kind == AgentKind::Cli,
                AgentFilter::Desktop => {
                    matches!(a.kind, AgentKind::DesktopPe | AgentKind::NativeElf)
                }
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn selected_agent(&self) -> Option<&AgentEntry> {
        self.agents.get(self.selected_agent_idx)
    }

    pub fn build_launch_plan(&self) -> Option<LaunchPlan> {
        let ag = self.selected_agent()?;
        if !ag.installed {
            // Not installed -> launch `/bin/term.elf` so user can run `pkg install ...`
            return Some(LaunchPlan {
                agent_name: String::from(ag.name),
                exec_path: String::from("/bin/term.elf"),
                args: String::new(),
                cwd: String::from("/home"),
                is_install_fallback: true,
                install_cmd: ag.install_cmd(),
            });
        }
        let lower = ag.resolved_path.to_ascii_lowercase();
        if lower.ends_with(".exe") || ag.kind == AgentKind::DesktopPe {
            Some(LaunchPlan {
                agent_name: String::from(ag.name),
                exec_path: String::from("/bin/peldr.elf"),
                args: ag.resolved_path.clone(),
                cwd: ag.resolved_cwd.clone(),
                is_install_fallback: false,
                install_cmd: ag.install_cmd(),
            })
        } else if lower.ends_with(".elf") || ag.kind == AgentKind::NativeElf {
            Some(LaunchPlan {
                agent_name: String::from(ag.name),
                exec_path: ag.resolved_path.clone(),
                args: String::new(),
                cwd: ag.resolved_cwd.clone(),
                is_install_fallback: false,
                install_cmd: ag.install_cmd(),
            })
        } else {
            // CLI agent inside Terminal
            Some(LaunchPlan {
                agent_name: String::from(ag.name),
                exec_path: String::from("/bin/term.elf"),
                args: String::new(),
                cwd: ag.resolved_cwd.clone(),
                is_install_fallback: false,
                install_cmd: ag.install_cmd(),
            })
        }
    }

    // ---------------- Persistence & Exports ----------------

    pub fn save_workspace_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let json = export_workspace_json(self);
        fs.write_file(APPDATA_WORKSPACE_PATH, json.as_bytes())?;
        self.set_status(
            format!("Saved redacted workspace to {APPDATA_WORKSPACE_PATH}"),
            false,
        );
        Ok(())
    }

    pub fn load_workspace_fs<F: FsBackend>(&mut self, fs: &F) {
        if let Ok(bytes) = fs.read_file(APPDATA_WORKSPACE_PATH, 256 * 1024) {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                let _ = import_workspace_json(self, text);
            }
        }
        self.recompute_tokens();
    }

    pub fn export_md_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let md = export_chat_markdown(self);
        fs.write_file(EXPORT_MD_PATH, md.as_bytes())?;
        self.set_status(
            format!("Exported Markdown ({} B) -> {EXPORT_MD_PATH}", md.len()),
            false,
        );
        Ok(())
    }

    pub fn export_pdf_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let pdf = export_chat_pdf(self);
        fs.write_file(EXPORT_PDF_PATH, &pdf)?;
        self.set_status(
            format!("Exported PDF 1.4 ({} B) -> {EXPORT_PDF_PATH}", pdf.len()),
            false,
        );
        Ok(())
    }

    pub fn export_json_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let json = export_workspace_json(self);
        fs.write_file(EXPORT_JSON_PATH, json.as_bytes())?;
        self.set_status(
            format!(
                "Exported redacted JSON ({} B) -> {EXPORT_JSON_PATH}",
                json.len()
            ),
            false,
        );
        Ok(())
    }

    // ---------------- Safe UTF-8 Keyboard Editing ----------------

    pub fn focus_field(&mut self, field: FocusField) {
        self.focus = field;
        self.cursor = self.active_field_char_len();
    }

    pub fn active_field_char_len(&self) -> usize {
        match self.focus {
            FocusField::None => 0,
            FocusField::ChatInput => self.chat_input.chars().count(),
            FocusField::RagQuery => self.rag_query.chars().count(),
            FocusField::ProviderUrl => self.active_profile().endpoint_url.chars().count(),
            FocusField::ProviderModel => self.active_profile().model.chars().count(),
            FocusField::ProviderApiKey => self.active_profile().api_key.chars().count(),
        }
    }

    fn active_field_mut(&mut self) -> Option<&mut String> {
        match self.focus {
            FocusField::None => None,
            FocusField::ChatInput => Some(&mut self.chat_input),
            FocusField::RagQuery => Some(&mut self.rag_query),
            FocusField::ProviderUrl => Some(&mut self.profiles[self.active_provider.index()].endpoint_url),
            FocusField::ProviderModel => Some(&mut self.profiles[self.active_provider.index()].model),
            FocusField::ProviderApiKey => Some(&mut self.profiles[self.active_provider.index()].api_key),
        }
    }

    pub fn insert_char_active(&mut self, ch: char) -> bool {
        let max_chars = match self.focus {
            FocusField::ChatInput => 512,
            FocusField::RagQuery => 160,
            FocusField::ProviderUrl => 220,
            FocusField::ProviderModel => 96,
            FocusField::ProviderApiKey => 256,
            FocusField::None => return false,
        };
        let cur = self.cursor;
        let Some(field) = self.active_field_mut() else {
            return false;
        };
        let len = field.chars().count();
        if len >= max_chars {
            return false;
        }
        let pos = cur.min(len);
        let byte_idx = char_to_byte_idx(field, pos);
        field.insert(byte_idx, ch);
        self.cursor = pos + 1;
        if self.focus == FocusField::ChatInput {
            self.recompute_tokens();
        }
        true
    }

    pub fn paste_active(&mut self, text: &str) -> bool {
        let mut changed = false;
        for ch in text.chars() {
            if ch == '\n' || ch == '\r' || (ch as u32) < 0x20 {
                continue;
            }
            if !self.insert_char_active(ch) {
                break;
            }
            changed = true;
        }
        changed
    }

    pub fn backspace_active(&mut self) -> bool {
        let cur = self.cursor;
        let Some(field) = self.active_field_mut() else {
            return false;
        };
        let len = field.chars().count();
        let pos = cur.min(len);
        if pos == 0 {
            return false;
        }
        let start_b = char_to_byte_idx(field, pos - 1);
        let end_b = char_to_byte_idx(field, pos);
        field.replace_range(start_b..end_b, "");
        self.cursor = pos - 1;
        if self.focus == FocusField::ChatInput {
            self.recompute_tokens();
        }
        true
    }

    pub fn delete_active(&mut self) -> bool {
        let cur = self.cursor;
        let Some(field) = self.active_field_mut() else {
            return false;
        };
        let len = field.chars().count();
        let pos = cur.min(len);
        if pos >= len {
            return false;
        }
        let start_b = char_to_byte_idx(field, pos);
        let end_b = char_to_byte_idx(field, pos + 1);
        field.replace_range(start_b..end_b, "");
        if self.focus == FocusField::ChatInput {
            self.recompute_tokens();
        }
        true
    }

    pub fn move_cursor(&mut self, delta: isize) {
        let len = self.active_field_char_len() as isize;
        let cur = self.cursor as isize;
        self.cursor = (cur + delta).clamp(0, len) as usize;
    }

    pub fn cycle_focus_in_tab(&mut self, backward: bool) {
        let order: &[FocusField] = match self.tab {
            AppTab::Chat => &[FocusField::ChatInput],
            AppTab::Rag => &[FocusField::RagQuery],
            AppTab::Agents => &[FocusField::None],
            AppTab::Providers => &[
                FocusField::ProviderUrl,
                FocusField::ProviderModel,
                FocusField::ProviderApiKey,
            ],
        };
        let pos = order.iter().position(|&f| f == self.focus).unwrap_or(0);
        let next = if backward {
            (pos + order.len() - 1) % order.len()
        } else {
            (pos + 1) % order.len()
        };
        self.focus_field(order[next]);
    }
}

fn probe_agent_binary<F: FsBackend>(
    fs: &F,
    base_dir: &str,
    default_bin: &str,
    kind: AgentKind,
) -> String {
    let direct = format!("{base_dir}/{default_bin}");
    if fs.read_file(&direct, 4).is_ok() {
        return direct;
    }
    // Check common subpaths (`bin/`, `app/`, root)
    for sub in ["", "bin", "app"] {
        let dir = if sub.is_empty() {
            String::from(base_dir)
        } else {
            format!("{base_dir}/{sub}")
        };
        if let Ok(entries) = fs.list_dir(&dir) {
            for ent in &entries {
                if ent.is_dir {
                    continue;
                }
                let low = ent.name.to_ascii_lowercase();
                let matches = match kind {
                    AgentKind::NativeElf => low.ends_with(".elf"),
                    AgentKind::DesktopPe => low.ends_with(".exe") || low.ends_with(".elf"),
                    AgentKind::Cli => {
                        low == default_bin
                            || low.ends_with(".elf")
                            || low.ends_with(".exe")
                            || low.ends_with(".sh")
                    }
                };
                if matches {
                    return format!("{dir}/{}", ent.name);
                }
            }
        }
    }
    direct
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

pub fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        return String::from(s);
    }
    if max_chars <= 3 {
        return s.chars().take(max_chars).collect();
    }
    let mut out: String = s.chars().take(max_chars - 3).collect();
    out.push_str("...");
    out
}

/// Deterministic pixel layout for 900x600 window.
pub struct Layout {
    pub app_ctl_rect: Rect,
    pub tabs: [Rect; 4],
    pub btn_save: Rect,
    pub btn_exp_md: Rect,
    pub btn_exp_pdf: Rect,
    pub btn_exp_json: Rect,
    pub status_bar: Rect,

    // Tab 1: Chat & Models
    pub chat_sidebar: Rect,
    pub chat_providers: [Rect; 6],
    pub btn_model_prev: Rect,
    pub model_box: Rect,
    pub btn_model_next: Rect,
    pub lbl_temp: Rect,
    pub btn_temp_dec: Rect,
    pub btn_temp_inc: Rect,
    pub lbl_maxtok: Rect,
    pub btn_maxtok_dec: Rect,
    pub btn_maxtok_inc: Rect,
    pub chat_presets: [Rect; 4],
    pub chk_attach_rag: Rect,
    pub btn_mode_toggle: Rect,
    pub btn_new_chat: Rect,
    pub btn_clear_chat: Rect,
    pub token_card: Rect,
    pub chat_header: Rect,
    pub btn_chat_up: Rect,
    pub btn_chat_down: Rect,
    pub chat_viewport: Rect,
    pub quick_chips: [Rect; 3],
    pub in_chat_prompt: Rect,
    pub btn_send_offline: Rect,
    pub btn_send_live: Rect,

    // Tab 2: Knowledge RAG
    pub rag_sidebar: Rect,
    pub btn_rag_index: Rect,
    pub btn_rag_reset: Rect,
    pub chk_rag_tab_attach: Rect,
    pub rag_doc_rows: [Rect; 6],
    pub btn_rag_doc_prev: Rect,
    pub btn_rag_doc_next: Rect,
    pub rag_stats_card: Rect,
    pub in_rag_query: Rect,
    pub btn_rag_search: Rect,
    pub btn_rag_clear: Rect,
    pub rag_hit_cards: [Rect; 3],
    pub rag_inspector: Rect,
    pub btn_rag_use_in_chat: Rect,
    pub rag_cite_badge: Rect,

    // Tab 3: Agents & MCP
    pub agent_filters: [Rect; 4],
    pub btn_agents_rescan: Rect,
    pub agent_rows: [Rect; 6],
    pub btn_agent_prev: Rect,
    pub agent_page_lbl: Rect,
    pub btn_agent_next: Rect,
    pub btn_agent_launch: Rect,
    pub btn_agent_copy_cmd: Rect,
    pub mcp_hdr: Rect,
    pub btn_mcp_probe: Rect,
    pub mcp_rows: [Rect; 5],
    pub mcp_inspector: Rect,
    pub btn_mcp_toggle: Rect,
    pub mcp_status_badge: Rect,

    // Tab 4: Providers & Zero-Leak BYOK
    pub prov_sidebar: Rect,
    pub prov_cards: [Rect; 6],
    pub prov_policy_card: Rect,
    pub in_prov_url: Rect,
    pub in_prov_model: Rect,
    pub btn_prov_model_cycle: Rect,
    pub in_prov_api_key: Rect,
    pub btn_clear_key: Rect,
    pub lbl_prov_timeout: Rect,
    pub btn_timeout_dec: Rect,
    pub btn_timeout_inc: Rect,
    pub chk_verify_tls: Rect,
    pub btn_test_endpoint: Rect,
    pub btn_reset_provider: Rect,
    pub btn_save_redacted: Rect,
    pub sec_shield_box: Rect,
    pub wire_preview_box: Rect,
}

impl Layout {
    pub fn compute() -> Self {
        let tabs = [
            Rect::from_xywh(10, 33, 140, 26),
            Rect::from_xywh(156, 33, 140, 26),
            Rect::from_xywh(302, 33, 140, 26),
            Rect::from_xywh(448, 33, 144, 26),
        ];

        let mut chat_providers = [Rect::from_xywh(0, 0, 1, 1); 6];
        for i in 0..6 {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            chat_providers[i] = Rect::from_xywh(14 + col * 114, 90 + row * 31, 108, 26);
        }

        let mut chat_presets = [Rect::from_xywh(0, 0, 1, 1); 4];
        for i in 0..4 {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            chat_presets[i] = Rect::from_xywh(14 + col * 114, 326 + row * 30, 108, 25);
        }

        let quick_chips = [
            Rect::from_xywh(254, 480, 207, 26),
            Rect::from_xywh(467, 480, 207, 26),
            Rect::from_xywh(680, 480, 208, 26),
        ];

        let mut rag_doc_rows = [Rect::from_xywh(0, 0, 1, 1); 6];
        for i in 0..6 {
            rag_doc_rows[i] = Rect::from_xywh(14, 160 + (i as i32) * 54, 264, 48);
        }

        let mut rag_hit_cards = [Rect::from_xywh(0, 0, 1, 1); 3];
        for i in 0..3 {
            rag_hit_cards[i] = Rect::from_xywh(296, 114 + (i as i32) * 78, 592, 72);
        }

        let agent_filters = [
            Rect::from_xywh(14, 74, 72, 26),
            Rect::from_xywh(92, 74, 88, 26),
            Rect::from_xywh(186, 74, 62, 26),
            Rect::from_xywh(254, 74, 82, 26),
        ];

        let mut agent_rows = [Rect::from_xywh(0, 0, 1, 1); 6];
        for i in 0..6 {
            agent_rows[i] = Rect::from_xywh(14, 108 + (i as i32) * 60, 468, 54);
        }

        let mut mcp_rows = [Rect::from_xywh(0, 0, 1, 1); 5];
        for i in 0..5 {
            mcp_rows[i] = Rect::from_xywh(502, 108 + (i as i32) * 48, 386, 42);
        }

        let mut prov_cards = [Rect::from_xywh(0, 0, 1, 1); 6];
        for i in 0..6 {
            prov_cards[i] = Rect::from_xywh(14, 98 + (i as i32) * 64, 236, 58);
        }

        Self {
            app_ctl_rect: Rect::from_xywh(10, 4, 800, 24),
            tabs,
            btn_save: Rect::from_xywh(640, 33, 58, 26),
            btn_exp_md: Rect::from_xywh(704, 33, 56, 26),
            btn_exp_pdf: Rect::from_xywh(766, 33, 56, 26),
            btn_exp_json: Rect::from_xywh(828, 33, 62, 26),
            status_bar: Rect::from_xywh(8, 574, 884, 23),

            // Tab 1
            chat_sidebar: Rect::from_xywh(6, BODY_TOP, 238, BODY_BOT - BODY_TOP),
            chat_providers,
            btn_model_prev: Rect::from_xywh(14, 206, 28, 26),
            model_box: Rect::from_xywh(46, 206, 158, 26),
            btn_model_next: Rect::from_xywh(208, 206, 28, 26),
            lbl_temp: Rect::from_xywh(14, 242, 134, 26),
            btn_temp_dec: Rect::from_xywh(152, 242, 38, 26),
            btn_temp_inc: Rect::from_xywh(196, 242, 40, 26),
            lbl_maxtok: Rect::from_xywh(14, 274, 134, 26),
            btn_maxtok_dec: Rect::from_xywh(152, 274, 38, 26),
            btn_maxtok_inc: Rect::from_xywh(196, 274, 40, 26),
            chat_presets,
            chk_attach_rag: Rect::from_xywh(14, 394, 222, 26),
            btn_mode_toggle: Rect::from_xywh(14, 426, 222, 26),
            btn_new_chat: Rect::from_xywh(14, 458, 108, 26),
            btn_clear_chat: Rect::from_xywh(128, 458, 108, 26),
            token_card: Rect::from_xywh(14, 494, 222, 68),
            chat_header: Rect::from_xywh(254, 72, 520, 28),
            btn_chat_up: Rect::from_xywh(780, 72, 50, 28),
            btn_chat_down: Rect::from_xywh(836, 72, 52, 28),
            chat_viewport: Rect::from_xywh(254, 106, 634, 368),
            quick_chips,
            in_chat_prompt: Rect::from_xywh(254, 518, 426, 38),
            btn_send_offline: Rect::from_xywh(686, 518, 100, 38),
            btn_send_live: Rect::from_xywh(792, 518, 96, 38),

            // Tab 2
            rag_sidebar: Rect::from_xywh(6, BODY_TOP, 280, BODY_BOT - BODY_TOP),
            btn_rag_index: Rect::from_xywh(14, 74, 130, 28),
            btn_rag_reset: Rect::from_xywh(150, 74, 128, 28),
            chk_rag_tab_attach: Rect::from_xywh(14, 108, 264, 26),
            rag_doc_rows,
            btn_rag_doc_prev: Rect::from_xywh(14, 492, 128, 26),
            btn_rag_doc_next: Rect::from_xywh(150, 492, 128, 26),
            rag_stats_card: Rect::from_xywh(14, 526, 264, 38),
            in_rag_query: Rect::from_xywh(296, 74, 404, 30),
            btn_rag_search: Rect::from_xywh(706, 74, 96, 30),
            btn_rag_clear: Rect::from_xywh(808, 74, 80, 30),
            rag_hit_cards,
            rag_inspector: Rect::from_xywh(296, 356, 592, 168),
            btn_rag_use_in_chat: Rect::from_xywh(296, 532, 210, 30),
            rag_cite_badge: Rect::from_xywh(512, 532, 376, 30),

            // Tab 3
            agent_filters,
            btn_agents_rescan: Rect::from_xywh(388, 74, 94, 26),
            agent_rows,
            btn_agent_prev: Rect::from_xywh(14, 476, 92, 26),
            agent_page_lbl: Rect::from_xywh(112, 476, 150, 26),
            btn_agent_next: Rect::from_xywh(268, 476, 92, 26),
            btn_agent_launch: Rect::from_xywh(14, 514, 224, 36),
            btn_agent_copy_cmd: Rect::from_xywh(246, 514, 236, 36),
            mcp_hdr: Rect::from_xywh(502, 74, 276, 26),
            btn_mcp_probe: Rect::from_xywh(784, 74, 104, 26),
            mcp_rows,
            mcp_inspector: Rect::from_xywh(502, 356, 386, 150),
            btn_mcp_toggle: Rect::from_xywh(502, 514, 186, 36),
            mcp_status_badge: Rect::from_xywh(696, 514, 192, 36),

            // Tab 4
            prov_sidebar: Rect::from_xywh(6, BODY_TOP, 252, BODY_BOT - BODY_TOP),
            prov_cards,
            prov_policy_card: Rect::from_xywh(14, 492, 236, 70),
            in_prov_url: Rect::from_xywh(274, 94, 610, 30),
            in_prov_model: Rect::from_xywh(274, 150, 480, 30),
            btn_prov_model_cycle: Rect::from_xywh(760, 150, 124, 30),
            in_prov_api_key: Rect::from_xywh(274, 206, 444, 30),
            btn_clear_key: Rect::from_xywh(724, 206, 160, 30),
            lbl_prov_timeout: Rect::from_xywh(274, 248, 126, 28),
            btn_timeout_dec: Rect::from_xywh(406, 248, 34, 28),
            btn_timeout_inc: Rect::from_xywh(446, 248, 34, 28),
            chk_verify_tls: Rect::from_xywh(496, 248, 220, 28),
            btn_test_endpoint: Rect::from_xywh(274, 286, 186, 30),
            btn_reset_provider: Rect::from_xywh(468, 286, 174, 30),
            btn_save_redacted: Rect::from_xywh(650, 286, 234, 30),
            sec_shield_box: Rect::from_xywh(274, 328, 610, 44),
            wire_preview_box: Rect::from_xywh(274, 378, 610, 184),
        }
    }

    pub fn hit_test(&self, x: i32, y: i32, tab: AppTab) -> Option<Hit> {
        for (i, r) in self.tabs.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::Tab(AppTab::ALL[i]));
            }
        }
        if self.btn_save.contains_point(x, y) {
            return Some(Hit::SaveWorkspace);
        }
        if self.btn_exp_md.contains_point(x, y) {
            return Some(Hit::ExportMd);
        }
        if self.btn_exp_pdf.contains_point(x, y) {
            return Some(Hit::ExportPdf);
        }
        if self.btn_exp_json.contains_point(x, y) {
            return Some(Hit::ExportJson);
        }

        match tab {
            AppTab::Chat => {
                for (i, r) in self.chat_providers.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::ChatProvider(i));
                    }
                }
                if self.btn_model_prev.contains_point(x, y) {
                    return Some(Hit::ModelPrev);
                }
                if self.btn_model_next.contains_point(x, y) {
                    return Some(Hit::ModelNext);
                }
                if self.btn_temp_dec.contains_point(x, y) {
                    return Some(Hit::TempDec);
                }
                if self.btn_temp_inc.contains_point(x, y) {
                    return Some(Hit::TempInc);
                }
                if self.btn_maxtok_dec.contains_point(x, y) {
                    return Some(Hit::MaxTokDec);
                }
                if self.btn_maxtok_inc.contains_point(x, y) {
                    return Some(Hit::MaxTokInc);
                }
                for (i, r) in self.chat_presets.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::Preset(i));
                    }
                }
                if self.chk_attach_rag.contains_point(x, y) {
                    return Some(Hit::ToggleAttachRag);
                }
                if self.btn_mode_toggle.contains_point(x, y) {
                    return Some(Hit::ToggleSendMode);
                }
                if self.btn_new_chat.contains_point(x, y) {
                    return Some(Hit::NewChat);
                }
                if self.btn_clear_chat.contains_point(x, y) {
                    return Some(Hit::ClearChat);
                }
                if self.btn_chat_up.contains_point(x, y) {
                    return Some(Hit::ChatScrollUp);
                }
                if self.btn_chat_down.contains_point(x, y) {
                    return Some(Hit::ChatScrollDown);
                }
                for (i, r) in self.quick_chips.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::QuickPrompt(i));
                    }
                }
                if self.in_chat_prompt.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::ChatInput));
                }
                if self.btn_send_offline.contains_point(x, y) {
                    return Some(Hit::SendOffline);
                }
                if self.btn_send_live.contains_point(x, y) {
                    return Some(Hit::SendLive);
                }
            }
            AppTab::Rag => {
                if self.btn_rag_index.contains_point(x, y) {
                    return Some(Hit::RagIndexHome);
                }
                if self.btn_rag_reset.contains_point(x, y) {
                    return Some(Hit::RagResetDocs);
                }
                if self.chk_rag_tab_attach.contains_point(x, y) {
                    return Some(Hit::ToggleAttachRag);
                }
                for (i, r) in self.rag_doc_rows.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::RagDocRow(i));
                    }
                }
                if self.btn_rag_doc_prev.contains_point(x, y) {
                    return Some(Hit::RagDocPrev);
                }
                if self.btn_rag_doc_next.contains_point(x, y) {
                    return Some(Hit::RagDocNext);
                }
                if self.in_rag_query.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::RagQuery));
                }
                if self.btn_rag_search.contains_point(x, y) {
                    return Some(Hit::RagSearch);
                }
                if self.btn_rag_clear.contains_point(x, y) {
                    return Some(Hit::RagClearQuery);
                }
                for (i, r) in self.rag_hit_cards.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::RagHitRow(i));
                    }
                }
                if self.btn_rag_use_in_chat.contains_point(x, y) {
                    return Some(Hit::RagUseInChat);
                }
            }
            AppTab::Agents => {
                for (i, r) in self.agent_filters.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::AgentFilter(i));
                    }
                }
                if self.btn_agents_rescan.contains_point(x, y) {
                    return Some(Hit::AgentsRescan);
                }
                for (i, r) in self.agent_rows.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::AgentRow(i));
                    }
                }
                if self.btn_agent_prev.contains_point(x, y) {
                    return Some(Hit::AgentPagePrev);
                }
                if self.btn_agent_next.contains_point(x, y) {
                    return Some(Hit::AgentPageNext);
                }
                if self.btn_agent_launch.contains_point(x, y) {
                    return Some(Hit::AgentLaunch);
                }
                if self.btn_agent_copy_cmd.contains_point(x, y) {
                    return Some(Hit::AgentCopyCmd);
                }
                if self.btn_mcp_probe.contains_point(x, y) {
                    return Some(Hit::McpProbe);
                }
                for (i, r) in self.mcp_rows.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::McpRow(i));
                    }
                }
                if self.btn_mcp_toggle.contains_point(x, y) {
                    return Some(Hit::McpToggle);
                }
            }
            AppTab::Providers => {
                for (i, r) in self.prov_cards.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::ProvCard(i));
                    }
                }
                if self.in_prov_url.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::ProviderUrl));
                }
                if self.in_prov_model.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::ProviderModel));
                }
                if self.btn_prov_model_cycle.contains_point(x, y) {
                    return Some(Hit::ProvModelCycle);
                }
                if self.in_prov_api_key.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::ProviderApiKey));
                }
                if self.btn_clear_key.contains_point(x, y) {
                    return Some(Hit::ClearApiKey);
                }
                if self.btn_timeout_dec.contains_point(x, y) {
                    return Some(Hit::TimeoutDec);
                }
                if self.btn_timeout_inc.contains_point(x, y) {
                    return Some(Hit::TimeoutInc);
                }
                if self.chk_verify_tls.contains_point(x, y) {
                    return Some(Hit::ToggleVerifyTls);
                }
                if self.btn_test_endpoint.contains_point(x, y) {
                    return Some(Hit::TestEndpoint);
                }
                if self.btn_reset_provider.contains_point(x, y) {
                    return Some(Hit::ResetProvider);
                }
                if self.btn_save_redacted.contains_point(x, y) {
                    return Some(Hit::SaveRedactedConfig);
                }
            }
        }
        None
    }
}

pub fn quick_prompt_text(idx: usize) -> &'static str {
    QUICK_PROMPTS[idx % QUICK_PROMPTS.len()]
}
