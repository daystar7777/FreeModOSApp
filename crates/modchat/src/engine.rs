//! Pure core engine for ModChat AI (`no_std + alloc`, zero-float).
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};

use crate::json::{parse_json, pretty_format_raw, push_json_str};
use crate::layout::{EndpointField, InspectorSubTab, Tab, MAX_VISIBLE_THREADS};

pub const MAX_TOKENS_STEPS: [u32; 6] = [128, 256, 512, 1024, 2048, 4096];

pub const QUICK_PROMPTS: [(&str, &str); 3] = [
    (
        "Explain REST vs Gemini",
        "Compare OpenAI /v1/chat/completions vs Gemini :generateContent JSON request schemas.",
    ),
    (
        "Rust no_std JSON tips",
        "Give me 3 concise tips for writing a safe no_std Rust JSON parser without panics.",
    ),
    (
        "Inspect wire payload",
        "Summarize the active endpoint, model, temperature, and estimated token budget for this chat.",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderKind {
    LlamaCpp = 0,
    OpenAi = 1,
    Gemini = 2,
}

impl ProviderKind {
    pub const ALL: [Self; 3] = [Self::LlamaCpp, Self::OpenAi, Self::Gemini];

    pub fn from_index(idx: usize) -> Self {
        match idx % 3 {
            0 => Self::LlamaCpp,
            1 => Self::OpenAi,
            _ => Self::Gemini,
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "openai" => Self::OpenAi,
            "gemini" => Self::Gemini,
            _ => Self::LlamaCpp,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::LlamaCpp => "llamacpp",
            Self::OpenAi => "openai",
            Self::Gemini => "gemini",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::LlamaCpp => "llama.cpp",
            Self::OpenAi => "OpenAI",
            Self::Gemini => "Gemini",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::LlamaCpp => "llama.cpp Local",
            Self::OpenAi => "OpenAI API",
            Self::Gemini => "Google Gemini",
        }
    }

    pub fn protocol_badge(self) -> &'static str {
        match self {
            Self::LlamaCpp => "llama.cpp v1",
            Self::OpenAi => "OpenAI v1",
            Self::Gemini => "Gemini v1beta",
        }
    }

    pub fn auth_header_short(self) -> &'static str {
        match self {
            Self::LlamaCpp => "Bearer (opt)",
            Self::OpenAi => "Bearer <key>",
            Self::Gemini => "x-goog-api-key",
        }
    }

    pub fn next(self) -> Self {
        Self::from_index(self as usize + 1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportMode {
    OfflineDemo,
    LiveHttp,
}

impl TransportMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OfflineDemo => "demo",
            Self::LiveHttp => "live",
        }
    }

    pub fn from_str(s: &str) -> Self {
        if s == "live" {
            Self::LiveHttp
        } else {
            Self::OfflineDemo
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointProfile {
    pub provider: ProviderKind,
    pub url: String,
    pub model: String,
    pub api_key: String,
    pub insecure_tls: bool,
}

impl EndpointProfile {
    pub fn default_for(provider: ProviderKind) -> Self {
        match provider {
            ProviderKind::LlamaCpp => Self {
                provider,
                url: String::from("http://10.0.2.2:8080/v1/chat/completions"),
                model: String::from("qwen2.5-coder-7b-instruct"),
                api_key: String::new(),
                insecure_tls: false,
            },
            ProviderKind::OpenAi => Self {
                provider,
                url: String::from("https://api.openai.com/v1/chat/completions"),
                model: String::from("gpt-4o-mini"),
                api_key: String::new(),
                insecure_tls: false,
            },
            ProviderKind::Gemini => Self {
                provider,
                url: String::from(
                    "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent",
                ),
                model: String::from("gemini-2.5-flash"),
                api_key: String::new(),
                insecure_tls: false,
            },
        }
    }

    /// Expands `{model}` templates (used by Gemini endpoints) into the effective target URL.
    pub fn resolved_url(&self) -> String {
        let model_clean = self.model.trim();
        let effective_model = if model_clean.is_empty() {
            "gemini-2.5-flash"
        } else {
            model_clean
        };
        if self.url.contains("{model}") {
            self.url.replace("{model}", effective_model)
        } else if self.provider == ProviderKind::Gemini
            && !self.url.contains(":generateContent")
            && !self.url.contains(":streamGenerateContent")
        {
            let base = self.url.trim_end_matches('/');
            format!("{base}/models/{effective_model}:generateContent")
        } else {
            self.url.clone()
        }
    }

    /// Returns a safe health/models probe URL for the `Test Endpoint` button.
    pub fn probe_url(&self) -> String {
        let resolved = self.resolved_url();
        if let Some(parsed) = parse_http_url(&resolved) {
            let scheme = if parsed.https { "https" } else { "http" };
            let default_port = if parsed.https { 443 } else { 80 };
            let host_port = if parsed.port == default_port {
                parsed.host.clone()
            } else {
                format!("{}:{}", parsed.host, parsed.port)
            };
            match self.provider {
                ProviderKind::LlamaCpp | ProviderKind::OpenAi => {
                    format!("{scheme}://{host_port}/v1/models")
                }
                ProviderKind::Gemini => {
                    format!("{scheme}://{host_port}/v1beta/models")
                }
            }
        } else {
            resolved
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemPreset {
    pub name: &'static str,
    pub badge: &'static str,
    pub prompt: &'static str,
}

pub const SYSTEM_PRESETS: [SystemPreset; 4] = [
    SystemPreset {
        name: "General Assistant",
        badge: "General",
        prompt: "You are ModChat AI, a crisp, accurate desktop assistant running natively on FreeModOS. Answer clearly with structured points and concise code blocks when helpful.",
    },
    SystemPreset {
        name: "Rust & OS Dev",
        badge: "Systems",
        prompt: "You are an expert Rust and OS systems engineer specializing in no_std crates, FreeModOS uitk GUIs, safe memory handling, and clean zero-float integer algorithms.",
    },
    SystemPreset {
        name: "Code Reviewer",
        badge: "Review",
        prompt: "Review code strictly for memory safety, panic paths, integer overflows, protocol edge cases, and readability. Lead with concrete findings and minimal fixes.",
    },
    SystemPreset {
        name: "Concise Explainer",
        badge: "Brief",
        prompt: "Explain technical topics in 3-5 short bullet points with one concrete example. Avoid filler prose.",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
    Error,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Error => "error",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "user" => Self::User,
            "error" => Self::Error,
            _ => Self::Assistant,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: Role,
    pub model_tag: String,
    pub meta_tag: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    pub id: u32,
    pub title: String,
    pub provider: ProviderKind,
    pub preset_idx: usize,
    pub system_prompt: String,
    pub messages: Vec<ChatMessage>,
}

impl Conversation {
    pub fn estimated_tokens(&self) -> u32 {
        let mut total = estimate_tokens(&self.system_prompt);
        for m in &self.messages {
            total = total.saturating_add(estimate_tokens(&m.content) + 4);
        }
        total
    }

    pub fn last_assistant_reply(&self) -> Option<&str> {
        self.messages
            .iter()
            .rev()
            .find(|m| m.role == Role::Assistant)
            .map(|m| m.content.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedEndpointUrl {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedReply {
    pub text: String,
    pub prompt_tokens: Option<u32>,
    pub completion_tokens: Option<u32>,
    pub total_tokens: Option<u32>,
    pub model_reported: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceEntry {
    pub tag: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct AppState {
    pub profiles: [EndpointProfile; 3],
    pub active_provider: ProviderKind,
    pub transport: TransportMode,
    pub temp_tenths: u8, // 0..=20 -> 0.0..=2.0 (zero-float!)
    pub max_tokens: u32,
    pub show_api_key: bool,

    pub conversations: Vec<Conversation>,
    pub active_conv: usize,
    pub next_conv_id: u32,
    pub thread_page_offset: usize,

    pub tab: Tab,
    pub inspector_sub: InspectorSubTab,
    pub active_ep_field: Option<EndpointField>,
    pub composer_focused: bool,
    pub sidebar_focused: bool,

    pub composer: String,
    pub composer_cursor: usize, // char index
    pub ep_cursor: usize,       // char index for active endpoint field

    pub chat_scroll_px: i32,
    pub chat_scroll_max: i32,
    pub chat_stick_bottom: bool,
    pub inspector_scroll_lines: usize,

    pub status_text: String,
    pub status_is_error: bool,
    pub last_http_status: String,
    pub last_rtt_ms: Option<u32>,
    pub last_response_raw: String,
    pub last_probe_diag: String,
    pub trace: Vec<TraceEntry>,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new_with_starters() -> Self {
        let profiles = [
            EndpointProfile::default_for(ProviderKind::LlamaCpp),
            EndpointProfile::default_for(ProviderKind::OpenAi),
            EndpointProfile::default_for(ProviderKind::Gemini),
        ];
        let conversations = default_starter_conversations();
        let initial_resp = default_starter_response_json();
        let mut sem_log = SemanticLogger::new("modchat");
        sem_log.record(
            0,
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            false,
            "app.start",
            "modchat",
            "ModChat AI started (Offline Demo)",
        );
        let mut st = Self {
            profiles,
            active_provider: ProviderKind::LlamaCpp,
            transport: TransportMode::OfflineDemo,
            temp_tenths: 7,
            max_tokens: 1024,
            show_api_key: false,
            conversations,
            active_conv: 0,
            next_conv_id: 4,
            thread_page_offset: 0,
            tab: Tab::Chat,
            inspector_sub: InspectorSubTab::Request,
            active_ep_field: None,
            composer_focused: true,
            sidebar_focused: false,
            composer: String::new(),
            composer_cursor: 0,
            ep_cursor: 0,
            chat_scroll_px: 0,
            chat_scroll_max: 0,
            chat_stick_bottom: true,
            inspector_scroll_lines: 0,
            status_text: String::from(
                "Ready · Offline Demo · Persisted in /home/.appdata/modchat",
            ),
            status_is_error: false,
            last_http_status: String::from("Demo 200"),
            last_rtt_ms: Some(0),
            last_response_raw: initial_resp,
            last_probe_diag: String::from(
                "Offline Demo mode active. Click 'Test Endpoint' to run a bounded 5s HTTP/TLS probe.",
            ),
            trace: vec![
                TraceEntry {
                    tag: String::from("BOOT"),
                    detail: String::from(
                        "ModChat AI initialized with 3 starter threads (offline-safe startup)",
                    ),
                },
                TraceEntry {
                    tag: String::from("MODE"),
                    detail: String::from(
                        "Transport: Offline Demo · Active profile: llama.cpp (10.0.2.2:8080)",
                    ),
                },
            ],
            sem_log,
        };
        st.sync_provider_from_active_conv();
        st
    }

    pub fn active_profile(&self) -> &EndpointProfile {
        &self.profiles[self.active_provider as usize]
    }

    pub fn active_profile_mut(&mut self) -> &mut EndpointProfile {
        &mut self.profiles[self.active_provider as usize]
    }

    pub fn current_conv(&self) -> &Conversation {
        let idx = self.active_conv.min(self.conversations.len().saturating_sub(1));
        &self.conversations[idx]
    }

    pub fn current_conv_mut(&mut self) -> &mut Conversation {
        if self.conversations.is_empty() {
            self.conversations.push(Conversation {
                id: self.next_conv_id,
                title: String::from("New Chat"),
                provider: self.active_provider,
                preset_idx: 0,
                system_prompt: String::from(SYSTEM_PRESETS[0].prompt),
                messages: Vec::new(),
            });
            self.next_conv_id = self.next_conv_id.saturating_add(1);
            self.active_conv = 0;
        }
        let idx = self.active_conv.min(self.conversations.len() - 1);
        self.active_conv = idx;
        &mut self.conversations[idx]
    }

    pub fn sync_provider_from_active_conv(&mut self) {
        if let Some(conv) = self.conversations.get(self.active_conv) {
            self.active_provider = conv.provider;
        }
    }

    pub fn set_provider(&mut self, provider: ProviderKind) {
        self.active_provider = provider;
        self.current_conv_mut().provider = provider;
        self.active_ep_field = None;
        self.inspector_scroll_lines = 0;
        let model = self.active_profile().model.clone();
        self.set_status(
            format!("Switched provider to {} ({model})", provider.title()),
            false,
        );
        self.push_trace(
            "PROV",
            format!("Selected {} · model={model}", provider.short_name()),
        );
    }

    pub fn toggle_transport(&mut self) {
        self.transport = match self.transport {
            TransportMode::OfflineDemo => TransportMode::LiveHttp,
            TransportMode::LiveHttp => TransportMode::OfflineDemo,
        };
        let label = match self.transport {
            TransportMode::OfflineDemo => "Offline Demo (instant local synthesis)",
            TransportMode::LiveHttp => "Live HTTP/HTTPS (5s bounded NetClient timeout)",
        };
        self.set_status(format!("Transport mode: {label}"), false);
        self.push_trace("MODE", format!("Transport -> {}", self.transport.as_str()));
    }

    pub fn apply_preset(&mut self, idx: usize) {
        let idx = idx.min(SYSTEM_PRESETS.len() - 1);
        let preset = SYSTEM_PRESETS[idx];
        let conv = self.current_conv_mut();
        conv.preset_idx = idx;
        conv.system_prompt = String::from(preset.prompt);
        self.set_status(format!("Applied preset: {}", preset.name), false);
        self.push_trace("PRESET", format!("System prompt -> {}", preset.name));
    }

    pub fn switch_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.sidebar_focused = false;
        match tab {
            Tab::Chat => {
                self.composer_focused = true;
                self.active_ep_field = None;
                self.set_status(String::from("Switched to Chat view"), false);
            }
            Tab::Endpoints => {
                self.composer_focused = false;
                self.set_status(String::from("Switched to Endpoints & provider settings"), false);
            }
            Tab::Inspector => {
                self.composer_focused = false;
                self.active_ep_field = None;
                self.set_status(String::from("Switched to HTTP/JSON Wire Inspector"), false);
            }
        }
    }

    pub fn select_inspector_sub(&mut self, sub: InspectorSubTab) {
        self.inspector_sub = sub;
        self.inspector_scroll_lines = 0;
        let label = match sub {
            InspectorSubTab::Request => "Inspector: Request JSON",
            InspectorSubTab::Response => "Inspector: Last Response",
            InspectorSubTab::Trace => "Inspector: HTTP Trace",
        };
        self.set_status(String::from(label), false);
    }

    pub fn new_conversation(&mut self) {
        let id = self.next_conv_id;
        self.next_conv_id = self.next_conv_id.saturating_add(1);
        let preset_idx = self.current_conv().preset_idx.min(SYSTEM_PRESETS.len() - 1);
        let provider = self.active_provider;
        let conv = Conversation {
            id,
            title: format!("New Chat #{id}"),
            provider,
            preset_idx,
            system_prompt: String::from(SYSTEM_PRESETS[preset_idx].prompt),
            messages: Vec::new(),
        };
        self.conversations.insert(0, conv);
        self.active_conv = 0;
        self.thread_page_offset = 0;
        self.tab = Tab::Chat;
        self.composer_focused = true;
        self.sidebar_focused = false;
        self.chat_scroll_px = 0;
        self.chat_stick_bottom = true;
        self.set_status(format!("Created conversation #{id}"), false);
        self.push_trace("CHAT", format!("Created new thread #{id}"));
    }

    pub fn select_conversation(&mut self, abs_idx: usize) {
        if abs_idx < self.conversations.len() {
            self.active_conv = abs_idx;
            if abs_idx < self.thread_page_offset {
                self.thread_page_offset = abs_idx;
            } else if abs_idx >= self.thread_page_offset + MAX_VISIBLE_THREADS {
                self.thread_page_offset = abs_idx + 1 - MAX_VISIBLE_THREADS;
            }
            self.sync_provider_from_active_conv();
            self.chat_stick_bottom = true;
            self.inspector_scroll_lines = 0;
            let title = self.conversations[abs_idx].title.clone();
            self.set_status(format!("Opened thread: {title}"), false);
        }
    }

    pub fn step_conversation(&mut self, delta: i32) -> bool {
        if self.conversations.is_empty() {
            return false;
        }
        let max_idx = self.conversations.len() - 1;
        let next = (self.active_conv as i32 + delta).clamp(0, max_idx as i32) as usize;
        if next == self.active_conv {
            return false;
        }
        self.select_conversation(next);
        true
    }

    pub fn delete_conversation(&mut self, abs_idx: usize) {
        if abs_idx >= self.conversations.len() {
            return;
        }
        if self.conversations.len() <= 1 {
            self.clear_current_messages();
            return;
        }
        let removed = self.conversations.remove(abs_idx);
        if self.active_conv >= self.conversations.len() {
            self.active_conv = self.conversations.len() - 1;
        }
        if self.thread_page_offset > 0
            && self.thread_page_offset + MAX_VISIBLE_THREADS > self.conversations.len()
        {
            self.thread_page_offset = self
                .conversations
                .len()
                .saturating_sub(MAX_VISIBLE_THREADS);
        }
        self.sync_provider_from_active_conv();
        self.chat_stick_bottom = true;
        self.set_status(format!("Deleted thread '{}'", removed.title), false);
        self.push_trace("CHAT", format!("Deleted thread '{}'", removed.title));
    }

    pub fn clear_current_messages(&mut self) {
        self.current_conv_mut().messages.clear();
        self.chat_scroll_px = 0;
        self.chat_stick_bottom = true;
        self.set_status(String::from("Cleared messages in active conversation"), false);
        self.push_trace("CHAT", String::from("Cleared current thread messages"));
    }

    pub fn step_temperature(&mut self, delta: i8) {
        let next = (self.temp_tenths as i16 + delta as i16).clamp(0, 20) as u8;
        self.set_temperature_tenths(next);
    }

    pub fn set_temperature_tenths(&mut self, tenths: u8) {
        let clamped = tenths.min(20);
        self.temp_tenths = clamped;
        self.set_status(
            format!("Temperature set to {}.{}", clamped / 10, clamped % 10),
            false,
        );
    }

    pub fn step_max_tokens(&mut self, up: bool) {
        let pos = MAX_TOKENS_STEPS
            .iter()
            .position(|&v| v >= self.max_tokens)
            .unwrap_or(3);
        let next = if up {
            (pos + 1).min(MAX_TOKENS_STEPS.len() - 1)
        } else {
            pos.saturating_sub(1)
        };
        self.set_max_tokens_value(MAX_TOKENS_STEPS[next]);
    }

    pub fn set_max_tokens_value(&mut self, val: u32) {
        let clamped = val.clamp(MAX_TOKENS_STEPS[0], MAX_TOKENS_STEPS[MAX_TOKENS_STEPS.len() - 1]);
        self.max_tokens = clamped;
        self.set_status(format!("Max tokens set to {}", self.max_tokens), false);
    }

    pub fn reset_active_provider(&mut self) {
        let prov = self.active_provider;
        self.profiles[prov as usize] = EndpointProfile::default_for(prov);
        self.set_status(format!("Reset {} profile to defaults", prov.title()), false);
        self.push_trace("CFG", format!("Reset {} endpoint defaults", prov.short_name()));
    }

    pub fn set_status(&mut self, text: String, is_error: bool) {
        self.status_text = text;
        self.status_is_error = is_error;
    }

    pub fn push_trace(&mut self, tag: &str, detail: String) {
        if self.trace.len() >= 48 {
            self.trace.remove(0);
        }
        self.trace.push(TraceEntry {
            tag: String::from(tag),
            detail,
        });
    }

    /// Commits a user prompt into the current conversation (returns the prompt if non-empty).
    pub fn push_user_prompt(&mut self, raw_prompt: &str) -> Option<String> {
        let prompt = raw_prompt.trim();
        if prompt.is_empty() {
            return None;
        }
        let prompt_string = String::from(prompt);
        let tok = estimate_tokens(&prompt_string);
        let conv = self.current_conv_mut();
        if conv.messages.is_empty() || conv.title.starts_with("New Chat") {
            conv.title = make_thread_title(&prompt_string);
        }
        conv.messages.push(ChatMessage {
            role: Role::User,
            model_tag: String::from("You"),
            meta_tag: format!("~{tok} tok"),
            content: prompt_string.clone(),
        });
        self.chat_stick_bottom = true;
        Some(prompt_string)
    }

    /// Executes an offline demo turn for `user_prompt` (already pushed onto conversation).
    pub fn finish_demo_reply(&mut self, user_prompt: &str) {
        let (reply, raw_json, p_tok, c_tok) = synthesize_demo_reply(self, user_prompt);
        let model = self.active_profile().model.clone();
        let prov = self.active_provider;
        let conv = self.current_conv_mut();
        conv.messages.push(ChatMessage {
            role: Role::Assistant,
            model_tag: format!("{} · {}", prov.short_name(), model),
            meta_tag: format!("Demo · {}+{} tok", p_tok, c_tok),
            content: reply,
        });
        self.last_http_status = String::from("Demo 200");
        self.last_rtt_ms = Some(0);
        self.last_response_raw = raw_json;
        self.chat_stick_bottom = true;
        self.set_status(
            format!(
                "Demo reply generated ({} format · {} tokens)",
                prov.protocol_badge(),
                p_tok + c_tok
            ),
            false,
        );
        self.push_trace(
            "DEMO",
            format!(
                "Synthesized {} response ({}+{} tok)",
                prov.short_name(),
                p_tok,
                c_tok
            ),
        );
    }

    /// Applies the outcome of a live HTTP/HTTPS POST call.
    pub fn apply_live_reply(
        &mut self,
        status_code: u16,
        rtt_ms: u32,
        raw_body: &str,
        transport_err: Option<&str>,
    ) {
        let prov = self.active_provider;
        let model = self.active_profile().model.clone();
        self.last_rtt_ms = Some(rtt_ms);

        if let Some(err) = transport_err {
            self.last_http_status = String::from("Net Err");
            self.last_response_raw = format!("{{\"transport_error\": \"{err}\"}}");
            self.last_probe_diag = format!("Live call failed ({rtt_ms} ms): {err}");
            let resolved_url = self.active_profile().resolved_url();
            let conv = self.current_conv_mut();
            conv.messages.push(ChatMessage {
                role: Role::Error,
                model_tag: format!("{} · Network", prov.short_name()),
                meta_tag: format!("Err · {rtt_ms} ms"),
                content: format!(
                    "Could not reach {resolved_url} ({err}).\nTip: Verify your endpoint URL/API key in the Endpoints tab, or toggle back to Offline Demo mode."
                ),
            });
            self.chat_stick_bottom = true;
            self.set_status(format!("Live request failed: {err}"), true);
            self.push_trace("ERR", format!("{err} ({rtt_ms} ms)"));
            return;
        }

        self.last_http_status = format!("HTTP {status_code}");
        self.last_response_raw = String::from(raw_body);
        match parse_provider_response(prov, status_code, raw_body) {
            Ok(parsed) => {
                let model_label = parsed.model_reported.unwrap_or(model);
                let tok_info = match (parsed.prompt_tokens, parsed.completion_tokens, parsed.total_tokens) {
                    (Some(p), Some(c), _) => format!("{p}+{c} tok · {rtt_ms} ms"),
                    (_, _, Some(t)) => format!("{t} tok · {rtt_ms} ms"),
                    _ => format!("HTTP {status_code} · {rtt_ms} ms"),
                };
                self.last_probe_diag =
                    format!("HTTP {status_code} OK ({rtt_ms} ms) · {}", prov.short_name());
                let conv = self.current_conv_mut();
                conv.messages.push(ChatMessage {
                    role: Role::Assistant,
                    model_tag: format!("{} · {}", prov.short_name(), model_label),
                    meta_tag: tok_info,
                    content: parsed.text,
                });
                self.chat_stick_bottom = true;
                self.set_status(
                    format!("Received HTTP {status_code} from {} ({rtt_ms} ms)", prov.short_name()),
                    false,
                );
                self.push_trace(
                    "HTTP",
                    format!("POST {} -> HTTP {status_code} ({rtt_ms} ms)", prov.short_name()),
                );
            }
            Err(err_msg) => {
                self.last_probe_diag = format!("HTTP {status_code} error ({rtt_ms} ms): {err_msg}");
                let conv = self.current_conv_mut();
                conv.messages.push(ChatMessage {
                    role: Role::Error,
                    model_tag: format!("{} · HTTP {status_code}", prov.short_name()),
                    meta_tag: format!("{rtt_ms} ms"),
                    content: err_msg.clone(),
                });
                self.chat_stick_bottom = true;
                self.set_status(format!("API error (HTTP {status_code}): {err_msg}"), true);
                self.push_trace("ERR", format!("HTTP {status_code}: {err_msg}"));
            }
        }
    }

    pub fn build_inspector_text(&self) -> String {
        match self.inspector_sub {
            InspectorSubTab::Request => {
                let json_body = build_chat_request_json(self, self.current_conv());
                let pretty_body = pretty_format_raw(&json_body);
                match build_http_wire_request(self.active_profile(), &json_body, true) {
                    Some((_, wire)) => {
                        if let Some((head, _)) = wire.split_once("\r\n\r\n") {
                            format!("{head}\n\n{pretty_body}")
                        } else {
                            pretty_body
                        }
                    }
                    None => format!(
                        "// Invalid endpoint URL: {}\n\n{pretty_body}",
                        self.active_profile().resolved_url()
                    ),
                }
            }
            InspectorSubTab::Response => {
                let status = &self.last_http_status;
                let rtt = self.last_rtt_ms.unwrap_or(0);
                let body = pretty_format_raw(&self.last_response_raw);
                format!("// Status: {status} · RTT: {rtt} ms\n\n{body}")
            }
            InspectorSubTab::Trace => {
                let mut out = String::from("// ModChat AI Event & Wire Trace\n");
                for (i, entry) in self.trace.iter().enumerate() {
                    out.push_str(&format!("{:02} [{}] {}\n", i + 1, entry.tag, entry.detail));
                }
                out
            }
        }
    }

    pub fn endpoint_field_text(&self, field: EndpointField) -> &str {
        match field {
            EndpointField::Url => &self.active_profile().url,
            EndpointField::Model => &self.active_profile().model,
            EndpointField::ApiKey => &self.active_profile().api_key,
            EndpointField::SystemPrompt => &self.current_conv().system_prompt,
        }
    }

    fn endpoint_field_text_mut(&mut self, field: EndpointField) -> &mut String {
        match field {
            EndpointField::Url => &mut self.active_profile_mut().url,
            EndpointField::Model => &mut self.active_profile_mut().model,
            EndpointField::ApiKey => &mut self.active_profile_mut().api_key,
            EndpointField::SystemPrompt => &mut self.current_conv_mut().system_prompt,
        }
    }

    pub fn focus_endpoint_field(&mut self, field: EndpointField) {
        self.active_ep_field = Some(field);
        self.composer_focused = false;
        self.sidebar_focused = false;
        self.ep_cursor = self.endpoint_field_text(field).chars().count();
    }

    pub fn set_composer_text(&mut self, text: &str) {
        self.composer = sanitize_single_line(text, 1024);
        self.composer_cursor = self.composer.chars().count();
        self.composer_focused = true;
        self.sidebar_focused = false;
        let tok = estimate_tokens(&self.composer);
        if self.composer.is_empty() {
            self.set_status(String::from("Cleared message composer"), false);
        } else {
            self.set_status(format!("Drafted prompt (~{tok} tok)"), false);
        }
    }

    pub fn set_endpoint_field_text(&mut self, field: EndpointField, text: &str) {
        let clean = sanitize_single_line(text, 512);
        let len = clean.chars().count();
        *self.endpoint_field_text_mut(field) = clean;
        self.active_ep_field = Some(field);
        self.composer_focused = false;
        self.sidebar_focused = false;
        self.ep_cursor = len;
        let msg = match field {
            EndpointField::Url => "Updated Endpoint URL",
            EndpointField::Model => "Updated Model ID",
            EndpointField::ApiKey => "Updated API Key (redacted)",
            EndpointField::SystemPrompt => "Updated System Prompt",
        };
        self.set_status(String::from(msg), false);
    }

    pub fn insert_char_active(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        if self.tab == Tab::Chat && self.composer_focused {
            if self.composer.chars().count() >= 1024 {
                return false;
            }
            insert_char_at(&mut self.composer, &mut self.composer_cursor, ch);
            return true;
        }
        if self.tab == Tab::Endpoints {
            if let Some(field) = self.active_ep_field {
                let mut cursor = self.ep_cursor;
                let s = self.endpoint_field_text_mut(field);
                if s.chars().count() >= 512 {
                    return false;
                }
                insert_char_at(s, &mut cursor, ch);
                self.ep_cursor = cursor;
                return true;
            }
        }
        false
    }

    pub fn paste_text_active(&mut self, clip: &str) -> bool {
        let mut changed = false;
        for ch in clip.chars() {
            let mapped = match ch {
                '\r' => continue,
                '\n' | '\t' => ' ',
                c if c.is_control() => continue,
                c => c,
            };
            if !self.insert_char_active(mapped) {
                break;
            }
            changed = true;
        }
        changed
    }

    pub fn backspace_active(&mut self) -> bool {
        if self.tab == Tab::Chat && self.composer_focused {
            return backspace_at(&mut self.composer, &mut self.composer_cursor);
        }
        if self.tab == Tab::Endpoints {
            if let Some(field) = self.active_ep_field {
                let mut cursor = self.ep_cursor;
                let s = self.endpoint_field_text_mut(field);
                let ok = backspace_at(s, &mut cursor);
                self.ep_cursor = cursor;
                return ok;
            }
        }
        false
    }

    pub fn delete_active(&mut self) -> bool {
        if self.tab == Tab::Chat && self.composer_focused {
            return delete_at(&mut self.composer, self.composer_cursor);
        }
        if self.tab == Tab::Endpoints {
            if let Some(field) = self.active_ep_field {
                let cursor = self.ep_cursor;
                let s = self.endpoint_field_text_mut(field);
                return delete_at(s, cursor);
            }
        }
        false
    }

    pub fn move_cursor_active(&mut self, delta: i32) -> bool {
        if self.tab == Tab::Chat && self.composer_focused {
            let max = self.composer.chars().count();
            let next = (self.composer_cursor as i32 + delta).clamp(0, max as i32) as usize;
            let changed = next != self.composer_cursor;
            self.composer_cursor = next;
            return changed;
        }
        if self.tab == Tab::Endpoints {
            if let Some(field) = self.active_ep_field {
                let max = self.endpoint_field_text(field).chars().count();
                let next = (self.ep_cursor as i32 + delta).clamp(0, max as i32) as usize;
                let changed = next != self.ep_cursor;
                self.ep_cursor = next;
                return changed;
            }
        }
        false
    }

    pub fn cursor_home_end(&mut self, end: bool) -> bool {
        if self.tab == Tab::Chat && self.composer_focused {
            let target = if end { self.composer.chars().count() } else { 0 };
            let changed = target != self.composer_cursor;
            self.composer_cursor = target;
            return changed;
        }
        if self.tab == Tab::Endpoints {
            if let Some(field) = self.active_ep_field {
                let target = if end {
                    self.endpoint_field_text(field).chars().count()
                } else {
                    0
                };
                let changed = target != self.ep_cursor;
                self.ep_cursor = target;
                return changed;
            }
        }
        false
    }

    pub fn visible_thread_range(&self) -> (usize, usize) {
        let len = self.conversations.len();
        let start = self.thread_page_offset.min(len.saturating_sub(1));
        let end = (start + MAX_VISIBLE_THREADS).min(len);
        (start, end)
    }

    pub fn active_visible_row(&self) -> Option<usize> {
        let (start, end) = self.visible_thread_range();
        if self.active_conv >= start && self.active_conv < end {
            Some(self.active_conv - start)
        } else {
            None
        }
    }

    pub fn page_threads(&mut self, next: bool) {
        let len = self.conversations.len();
        if len <= MAX_VISIBLE_THREADS {
            self.thread_page_offset = 0;
            return;
        }
        if next {
            self.thread_page_offset =
                (self.thread_page_offset + 1).min(len - MAX_VISIBLE_THREADS);
        } else {
            self.thread_page_offset = self.thread_page_offset.saturating_sub(1);
        }
    }
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn insert_char_at(s: &mut String, cursor: &mut usize, ch: char) {
    let len = s.chars().count();
    let idx = (*cursor).min(len);
    let byte_idx = char_to_byte_idx(s, idx);
    s.insert(byte_idx, ch);
    *cursor = idx + 1;
}

fn backspace_at(s: &mut String, cursor: &mut usize) -> bool {
    let len = s.chars().count();
    let idx = (*cursor).min(len);
    if idx == 0 {
        return false;
    }
    let start = char_to_byte_idx(s, idx - 1);
    let end = char_to_byte_idx(s, idx);
    s.replace_range(start..end, "");
    *cursor = idx - 1;
    true
}

fn delete_at(s: &mut String, cursor: usize) -> bool {
    let len = s.chars().count();
    if cursor >= len {
        return false;
    }
    let start = char_to_byte_idx(s, cursor);
    let end = char_to_byte_idx(s, cursor + 1);
    s.replace_range(start..end, "");
    true
}

/// Estimates token count using pure integer math (zero-float).
pub fn estimate_tokens(text: &str) -> u32 {
    let chars = text.chars().count() as u32;
    if chars == 0 {
        return 0;
    }
    (chars + 3) / 4
}

pub fn make_thread_title(prompt: &str) -> String {
    let trimmed = prompt.trim();
    let mut out = String::new();
    for ch in trimmed.chars().take(24) {
        if ch == '\n' || ch == '\r' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    if trimmed.chars().count() > 24 {
        out.push_str("...");
    }
    if out.is_empty() {
        String::from("New Chat")
    } else {
        out
    }
}

fn sanitize_single_line(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for ch in text.chars() {
        let mapped = match ch {
            '\r' => continue,
            '\n' | '\t' => ' ',
            c if c.is_control() => continue,
            c => c,
        };
        if count >= max_chars {
            break;
        }
        out.push(mapped);
        count += 1;
    }
    out
}

pub fn mask_secret(secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return String::from("(none)");
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() < 12 {
        return String::from("********");
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("sk-••••{tail}")
}

/// Parses an HTTP/HTTPS URL into host, port, and path+query.
pub fn parse_http_url(raw: &str) -> Option<ParsedEndpointUrl> {
    let raw = raw.trim();
    let (https, rest) = if let Some(r) = raw.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = raw.strip_prefix("http://") {
        (false, r)
    } else {
        return None;
    };
    let rest = rest.split('#').next()?;
    if rest.is_empty() {
        return None;
    }
    let split_idx = rest.find(|c| c == '/' || c == '?');
    let (authority, path_raw) = match split_idx {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return None;
    }
    let (host, port) = if let Some(colon) = authority.rfind(':') {
        let h = &authority[..colon];
        let p_str = &authority[colon + 1..];
        let p: u16 = p_str.parse().ok()?;
        if h.is_empty() || p == 0 {
            return None;
        }
        (h, p)
    } else {
        (authority, if https { 443 } else { 80 })
    };
    let path = if path_raw.starts_with('?') {
        format!("/{path_raw}")
    } else {
        String::from(path_raw)
    };
    Some(ParsedEndpointUrl {
        https,
        host: String::from(host),
        port,
        path,
    })
}

/// Parses a dotted-quad IPv4 string like `"10.0.2.2"` or `"127.0.0.1"`.
pub fn parse_ipv4(host: &str) -> Option<[u8; 4]> {
    let mut parts = host.split('.');
    let a: u8 = parts.next()?.parse().ok()?;
    let b: u8 = parts.next()?.parse().ok()?;
    let c: u8 = parts.next()?.parse().ok()?;
    let d: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some([a, b, c, d])
}

/// Builds the provider-specific JSON request body for OpenAI, llama.cpp, or Gemini.
pub fn build_chat_request_json(state: &AppState, conv: &Conversation) -> String {
    let profile = state.active_profile();
    let t_whole = state.temp_tenths / 10;
    let t_frac = state.temp_tenths % 10;
    let mut out = String::new();

    match state.active_provider {
        ProviderKind::LlamaCpp | ProviderKind::OpenAi => {
            out.push('{');
            out.push_str("\"model\":");
            push_json_str(&mut out, profile.model.trim());
            out.push_str(&format!(
                ",\"temperature\":{t_whole}.{t_frac},\"max_tokens\":{},\"stream\":false,\"messages\":[",
                state.max_tokens
            ));
            let mut first = true;
            if !conv.system_prompt.trim().is_empty() {
                out.push_str("{\"role\":\"system\",\"content\":");
                push_json_str(&mut out, conv.system_prompt.trim());
                out.push('}');
                first = false;
            }
            for msg in &conv.messages {
                if msg.role == Role::Error {
                    continue;
                }
                if !first {
                    out.push(',');
                }
                first = false;
                out.push_str("{\"role\":");
                push_json_str(&mut out, msg.role.as_str());
                out.push_str(",\"content\":");
                push_json_str(&mut out, &msg.content);
                out.push('}');
            }
            out.push_str("]}");
        }
        ProviderKind::Gemini => {
            out.push('{');
            if !conv.system_prompt.trim().is_empty() {
                out.push_str("\"system_instruction\":{\"parts\":[{\"text\":");
                push_json_str(&mut out, conv.system_prompt.trim());
                out.push_str("}]},");
            }
            out.push_str("\"contents\":[");
            let mut first = true;
            for msg in &conv.messages {
                if msg.role == Role::Error {
                    continue;
                }
                if !first {
                    out.push(',');
                }
                first = false;
                let role = if msg.role == Role::User {
                    "user"
                } else {
                    "model"
                };
                out.push_str("{\"role\":");
                push_json_str(&mut out, role);
                out.push_str(",\"parts\":[{\"text\":");
                push_json_str(&mut out, &msg.content);
                out.push_str("}]}");
            }
            out.push_str(&format!(
                "],\"generationConfig\":{{\"temperature\":{t_whole}.{t_frac},\"maxOutputTokens\":{}}}}}",
                state.max_tokens
            ));
        }
    }
    out
}

/// Builds the complete HTTP/1.1 POST wire request (masked when `mask_key` is true for Inspector).
pub fn build_http_wire_request(
    profile: &EndpointProfile,
    json_body: &str,
    mask_key: bool,
) -> Option<(ParsedEndpointUrl, String)> {
    let resolved = profile.resolved_url();
    let parsed = parse_http_url(&resolved)?;
    let default_port = if parsed.https { 443 } else { 80 };
    let host_header = if parsed.port == default_port {
        parsed.host.clone()
    } else {
        format!("{}:{}", parsed.host, parsed.port)
    };

    let mut req = String::with_capacity(256 + json_body.len());
    req.push_str("POST ");
    req.push_str(&parsed.path);
    req.push_str(" HTTP/1.1\r\nHost: ");
    req.push_str(&host_header);
    req.push_str("\r\nUser-Agent: ModChatAI/0.2 (FreeModOS)\r\nAccept: application/json\r\nAccept-Encoding: identity\r\nContent-Type: application/json\r\n");

    let key = profile.api_key.trim();
    if !key.is_empty() {
        let shown = if mask_key {
            mask_secret(key)
        } else {
            String::from(key)
        };
        match profile.provider {
            ProviderKind::Gemini => {
                req.push_str("x-goog-api-key: ");
                req.push_str(&shown);
                req.push_str("\r\n");
            }
            ProviderKind::OpenAi | ProviderKind::LlamaCpp => {
                req.push_str("Authorization: Bearer ");
                req.push_str(&shown);
                req.push_str("\r\n");
            }
        }
    }
    req.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        json_body.len()
    ));
    req.push_str(json_body);
    Some((parsed, req))
}

/// Builds a lightweight GET probe request for the `Test Endpoint` button.
pub fn build_http_probe_request(
    profile: &EndpointProfile,
    mask_key: bool,
) -> Option<(ParsedEndpointUrl, String)> {
    let probe = profile.probe_url();
    let parsed = parse_http_url(&probe)?;
    let default_port = if parsed.https { 443 } else { 80 };
    let host_header = if parsed.port == default_port {
        parsed.host.clone()
    } else {
        format!("{}:{}", parsed.host, parsed.port)
    };
    let mut req = format!(
        "GET {} HTTP/1.1\r\nHost: {host_header}\r\nUser-Agent: ModChatAI/0.2 (FreeModOS)\r\nAccept: application/json\r\nAccept-Encoding: identity\r\n",
        parsed.path
    );
    let key = profile.api_key.trim();
    if !key.is_empty() {
        let shown = if mask_key {
            mask_secret(key)
        } else {
            String::from(key)
        };
        match profile.provider {
            ProviderKind::Gemini => {
                req.push_str("x-goog-api-key: ");
                req.push_str(&shown);
                req.push_str("\r\n");
            }
            ProviderKind::OpenAi | ProviderKind::LlamaCpp => {
                req.push_str("Authorization: Bearer ");
                req.push_str(&shown);
                req.push_str("\r\n");
            }
        }
    }
    req.push_str("Connection: close\r\n\r\n");
    Some((parsed, req))
}

/// Parses an OpenAI, llama.cpp, or Gemini JSON response body.
pub fn parse_provider_response(
    provider: ProviderKind,
    status_code: u16,
    body: &str,
) -> Result<ParsedReply, String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(format!("Empty HTTP {status_code} response body"));
    }
    let root = parse_json(trimmed).map_err(|e| format!("Invalid JSON ({e})"))?;

    if status_code < 200 || status_code >= 300 {
        if let Some(msg) = root
            .get("error")
            .and_then(|e| e.get("message").and_then(|m| m.as_str()).or_else(|| e.as_str()))
        {
            return Err(String::from(msg));
        }
        return Err(format!("HTTP {status_code} error response"));
    }

    match provider {
        ProviderKind::OpenAi | ProviderKind::LlamaCpp => {
            let text = root
                .get("choices")
                .and_then(|c| c.get_idx(0))
                .and_then(|c0| {
                    c0.get("message")
                        .and_then(|m| m.get("content"))
                        .and_then(|s| s.as_str())
                        .or_else(|| c0.get("text").and_then(|s| s.as_str()))
                })
                .or_else(|| root.get("content").and_then(|s| s.as_str()))
                .ok_or_else(|| String::from("Missing choices[0].message.content in response"))?;
            let usage = root.get("usage");
            let prompt_tokens = usage
                .and_then(|u| u.get("prompt_tokens"))
                .and_then(|v| v.as_u64())
                .map(|v| v as u32);
            let completion_tokens = usage
                .and_then(|u| u.get("completion_tokens"))
                .and_then(|v| v.as_u64())
                .map(|v| v as u32);
            let total_tokens = usage
                .and_then(|u| u.get("total_tokens"))
                .and_then(|v| v.as_u64())
                .map(|v| v as u32);
            let model_reported = root.get("model").and_then(|m| m.as_str()).map(String::from);
            Ok(ParsedReply {
                text: String::from(text),
                prompt_tokens,
                completion_tokens,
                total_tokens,
                model_reported,
            })
        }
        ProviderKind::Gemini => {
            let parts = root
                .get("candidates")
                .and_then(|c| c.get_idx(0))
                .and_then(|c0| c0.get("content"))
                .and_then(|ct| ct.get("parts"))
                .and_then(|p| p.as_array())
                .ok_or_else(|| String::from("Missing candidates[0].content.parts in Gemini JSON"))?;
            let mut combined = String::new();
            for part in parts {
                if let Some(t) = part.get("text").and_then(|s| s.as_str()) {
                    if !combined.is_empty() {
                        combined.push('\n');
                    }
                    combined.push_str(t);
                }
            }
            if combined.is_empty() {
                return Err(String::from("Gemini response contained no text parts"));
            }
            let usage = root.get("usageMetadata");
            let prompt_tokens = usage
                .and_then(|u| u.get("promptTokenCount"))
                .and_then(|v| v.as_u64())
                .map(|v| v as u32);
            let completion_tokens = usage
                .and_then(|u| u.get("candidatesTokenCount"))
                .and_then(|v| v.as_u64())
                .map(|v| v as u32);
            let total_tokens = usage
                .and_then(|u| u.get("totalTokenCount"))
                .and_then(|v| v.as_u64())
                .map(|v| v as u32);
            let model_reported = root
                .get("modelVersion")
                .and_then(|m| m.as_str())
                .map(String::from);
            Ok(ParsedReply {
                text: combined,
                prompt_tokens,
                completion_tokens,
                total_tokens,
                model_reported,
            })
        }
    }
}

/// Evaluates simple binary integer arithmetic prompts like `24 * 16` or `1024 + 512` (zero-float).
fn try_eval_simple_math(prompt: &str) -> Option<(String, i64)> {
    let cleaned = prompt
        .trim()
        .trim_end_matches('?')
        .trim_start_matches("what is ")
        .trim_start_matches("calculate ")
        .trim_start_matches("calc ")
        .trim();
    let ops = ['+', '-', '*', '/'];
    for op in ops {
        if let Some(pos) = cleaned.find(op) {
            if pos == 0 {
                continue;
            }
            let left = cleaned[..pos].trim().parse::<i64>().ok()?;
            let right = cleaned[pos + 1..].trim().parse::<i64>().ok()?;
            let res = match op {
                '+' => left.checked_add(right)?,
                '-' => left.checked_sub(right)?,
                '*' => left.checked_mul(right)?,
                '/' => {
                    if right == 0 {
                        return None;
                    }
                    left.checked_div(right)?
                }
                _ => return None,
            };
            return Some((format!("{left} {op} {right}"), res));
        }
    }
    None
}

/// Context-aware Offline Demo assistant that also emits a wire-valid JSON response for Inspector.
pub fn synthesize_demo_reply(state: &AppState, user_prompt: &str) -> (String, String, u32, u32) {
    let low = user_prompt.to_ascii_lowercase();
    let conv = state.current_conv();
    let profile = state.active_profile();
    let preset = SYSTEM_PRESETS[conv.preset_idx.min(SYSTEM_PRESETS.len() - 1)];

    let reply = if let Some((expr, ans)) = try_eval_simple_math(&low) {
        format!("Computed with integer math (zero-float):\n`{expr} = {ans}`")
    } else if low.contains("gemini") || (low.contains("rest") && low.contains("openai")) {
        String::from(
            "OpenAI/llama.cpp vs Gemini REST schemas:\n\
- OpenAI & llama.cpp POST to `/v1/chat/completions` with `messages: [{role, content}]` and `Authorization: Bearer <key>`.\n\
- Gemini POSTs to `/v1beta/models/{model}:generateContent` with `system_instruction`, `contents: [{role: \"user\"|\"model\", parts: [{text}]}]`, and `x-goog-api-key`.\n\
```json\n\
{\"contents\":[{\"role\":\"user\",\"parts\":[{\"text\":\"Hello\"}]}],\n\
 \"generationConfig\":{\"temperature\":0.7,\"maxOutputTokens\":1024}}\n\
```\n\
Open the Inspector tab to see the live serialized JSON for your current provider.",
        )
    } else if low.contains("json") || low.contains("no_std") || low.contains("rust") {
        String::from(
            "3 rules for a panic-free `no_std` Rust JSON parser:\n\
1. Enforce a strict recursion depth cap (e.g. `MAX_DEPTH = 32`) so crafted inputs cannot overflow the stack.\n\
2. Slice UTF-8 safely via `char_indices()` and decode `\\uXXXX` surrogate pairs into `char::from_u32` with `U+FFFD` fallback.\n\
3. Keep numbers as integer strings/u64 to honor zero-float GUI constraints.\n\
```rust\n\
if depth > MAX_JSON_DEPTH {\n\
    return Err(\"JSON nesting too deep\");\n\
}\n\
```",
        )
    } else if low.contains("payload") || low.contains("inspect") || low.contains("budget") {
        let est = conv.estimated_tokens();
        format!(
            "Active session snapshot:\n\
- Provider: {} ({})\n\
- Endpoint: {}\n\
- Model: {} | Temp: {}.{} | Max Tokens: {}\n\
- System Preset: {}\n\
- Context Size: {} turns (~{} est. tokens)\n\
Switch to the Inspector tab to copy the exact HTTP/1.1 + JSON payload.",
            profile.provider.title(),
            profile.provider.protocol_badge(),
            profile.resolved_url(),
            profile.model,
            state.temp_tenths / 10,
            state.temp_tenths % 10,
            state.max_tokens,
            preset.name,
            conv.messages.len(),
            est
        )
    } else if low.contains("llama") || low.contains("local") || low.contains("qemu") {
        String::from(
            "Connecting to a local llama.cpp server from FreeModOS:\n\
1. Start `llama-server -m model.gguf --host 0.0.0.0 --port 8080` on the host.\n\
2. In ModChat's Endpoints tab, select `llama.cpp Local` (`http://10.0.2.2:8080/v1/chat/completions`).\n\
3. Switch Transport to `Live HTTP` and click `Test Endpoint` (5s bounded timeout).",
        )
    } else if low.contains("review") || low.contains("bug") || low.contains("security") {
        String::from(
            "Code Review Checklist (Systems / FreeModOS):\n\
- Check every syscall return (`open`, `read`, `write`, `mkdir`) without `.unwrap()`.\n\
- Bound all network calls with `NetClient::connect_until(now + 5s)` so offline hosts never freeze the UI.\n\
- Zeroize wire buffers containing API keys immediately after `send_all()`.",
        )
    } else {
        format!(
            "[{} · {}]\nReceived: \"{}\"\n\
- Active profile: {} (`{}`)\n\
- Temperature: {}.{} | Max output: {} tokens\n\
- Context turns: {} (~{} tokens)\n\
In Offline Demo mode, ModChat formats the full {} wire request in the Inspector tab and responds locally without network access. Toggle 'Live HTTP' in the top bar when ready to query a live server.",
            preset.badge,
            profile.provider.short_name(),
            user_prompt,
            profile.provider.title(),
            profile.model,
            state.temp_tenths / 10,
            state.temp_tenths % 10,
            state.max_tokens,
            conv.messages.len(),
            conv.estimated_tokens(),
            profile.provider.protocol_badge()
        )
    };

    let p_tok = conv.estimated_tokens();
    let c_tok = estimate_tokens(&reply);
    let raw_json = build_synthetic_response_json(profile.provider, &profile.model, &reply, p_tok, c_tok);
    (reply, raw_json, p_tok, c_tok)
}

fn build_synthetic_response_json(
    provider: ProviderKind,
    model: &str,
    reply: &str,
    prompt_tok: u32,
    comp_tok: u32,
) -> String {
    let total = prompt_tok.saturating_add(comp_tok);
    let mut out = String::new();
    match provider {
        ProviderKind::OpenAi | ProviderKind::LlamaCpp => {
            out.push_str("{\"id\":\"chatcmpl-modchat-demo\",\"object\":\"chat.completion\",\"model\":");
            push_json_str(&mut out, model);
            out.push_str(",\"choices\":[{\"index\":0,\"message\":{\"role\":\"assistant\",\"content\":");
            push_json_str(&mut out, reply);
            out.push_str("},\"finish_reason\":\"stop\"}],\"usage\":{");
            out.push_str(&format!(
                "\"prompt_tokens\":{prompt_tok},\"completion_tokens\":{comp_tok},\"total_tokens\":{total}}}"
            ));
            out.push('}');
        }
        ProviderKind::Gemini => {
            out.push_str("{\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":");
            push_json_str(&mut out, reply);
            out.push_str("}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{");
            out.push_str(&format!(
                "\"promptTokenCount\":{prompt_tok},\"candidatesTokenCount\":{comp_tok},\"totalTokenCount\":{total}}},\"modelVersion\":"
            ));
            push_json_str(&mut out, model);
            out.push('}');
        }
    }
    out
}

fn default_starter_conversations() -> Vec<Conversation> {
    vec![
        Conversation {
            id: 1,
            title: String::from("FreeModOS & REST APIs"),
            provider: ProviderKind::LlamaCpp,
            preset_idx: 1,
            system_prompt: String::from(SYSTEM_PRESETS[1].prompt),
            messages: vec![
                ChatMessage {
                    role: Role::User,
                    model_tag: String::from("You"),
                    meta_tag: String::from("~14 tok"),
                    content: String::from(
                        "Can I switch between llama.cpp, OpenAI, and Gemini without losing history?",
                    ),
                },
                ChatMessage {
                    role: Role::Assistant,
                    model_tag: String::from("llama.cpp · qwen2.5-coder-7b-instruct"),
                    meta_tag: String::from("Demo · 54 tok"),
                    content: String::from(
                        "Yes! Switch providers anytime in the top bar or Endpoints. ModChat translates turns between OpenAI `messages[]` and Gemini `contents[]` (`assistant` -> `model`) and saves threads under `/home/.appdata/modchat`.",
                    ),
                },
                ChatMessage {
                    role: Role::User,
                    model_tag: String::from("You"),
                    meta_tag: String::from("~16 tok"),
                    content: String::from(
                        "How does ModChat keep the UI responsive when an endpoint is offline?",
                    ),
                },
                ChatMessage {
                    role: Role::Assistant,
                    model_tag: String::from("llama.cpp · qwen2.5-coder-7b-instruct"),
                    meta_tag: String::from("Demo · 72 tok"),
                    content: String::from(
                        "Startup never blocks on network. Live HTTP calls run only on Send or Test Endpoint with a 5-second `NetClient` deadline:\n\
```rust\n\
let deadline = syscall::clock_ns().saturating_add(5_000_000_000);\n\
let mut net = NetClient::connect_until(deadline)?;\n\
```\n\
Open Inspector to preview the exact REST JSON payload before sending.",
                    ),
                },
            ],
        },
        Conversation {
            id: 2,
            title: String::from("Local llama.cpp Setup"),
            provider: ProviderKind::LlamaCpp,
            preset_idx: 0,
            system_prompt: String::from(SYSTEM_PRESETS[0].prompt),
            messages: vec![
                ChatMessage {
                    role: Role::User,
                    model_tag: String::from("You"),
                    meta_tag: String::from("~14 tok"),
                    content: String::from(
                        "What URL should I use to reach llama-server running on my host machine?",
                    ),
                },
                ChatMessage {
                    role: Role::Assistant,
                    model_tag: String::from("llama.cpp · qwen2.5-coder-7b-instruct"),
                    meta_tag: String::from("Demo · 52 tok"),
                    content: String::from(
                        "Use `http://10.0.2.2:8080/v1/chat/completions` inside QEMU user-mode networking, or your LAN IP on bare metal:\n\
```sh\n\
llama-server -m qwen2.5-coder-7b-q4_k_m.gguf --host 0.0.0.0 --port 8080\n\
```\n\
Then click Endpoints -> Live HTTP -> Test Endpoint to verify connectivity.",
                    ),
                },
            ],
        },
        Conversation {
            id: 3,
            title: String::from("Rust Code Review"),
            provider: ProviderKind::OpenAi,
            preset_idx: 2,
            system_prompt: String::from(SYSTEM_PRESETS[2].prompt),
            messages: vec![
                ChatMessage {
                    role: Role::User,
                    model_tag: String::from("You"),
                    meta_tag: String::from("~16 tok"),
                    content: String::from(
                        "Review: slicing a UTF-8 chat string at byte index `cursor` during backspace.",
                    ),
                },
                ChatMessage {
                    role: Role::Assistant,
                    model_tag: String::from("OpenAI · gpt-4o-mini"),
                    meta_tag: String::from("Demo · 46 tok"),
                    content: String::from(
                        "Finding: indexing by raw bytes panics on multi-byte UTF-8 (e.g. Hangul or emoji). Track cursor in Unicode scalar indices and convert via `s.char_indices().nth(idx)` before calling `replace_range`.",
                    ),
                },
            ],
        },
    ]
}

fn default_starter_response_json() -> String {
    build_synthetic_response_json(
        ProviderKind::LlamaCpp,
        "qwen2.5-coder-7b-instruct",
        "Yes! Click the provider pill in the top bar or open Endpoints. ModChat automatically translates multi-turn messages between OpenAI and Gemini schemas.",
        142,
        68,
    )
}

// ---------------------------------------------------------------------------
// Safe Persistence Serialization (/home/.appdata/modchat/config.txt & history.txt)
// ---------------------------------------------------------------------------

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '|' => out.push_str("\\p"),
            c => out.push(c),
        }
    }
    out
}

fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('p') => out.push('|'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn serialize_config(state: &AppState) -> String {
    let mut out = String::from("MODCHAT_CFG_V1\n");
    out.push_str(&format!("provider={}\n", state.active_provider.id()));
    out.push_str(&format!("transport={}\n", state.transport.as_str()));
    out.push_str(&format!("temp_tenths={}\n", state.temp_tenths));
    out.push_str(&format!("max_tokens={}\n", state.max_tokens));
    for p in &state.profiles {
        let id = p.provider.id();
        out.push_str(&format!("url.{id}={}\n", escape_field(&p.url)));
        out.push_str(&format!("model.{id}={}\n", escape_field(&p.model)));
        out.push_str(&format!(
            "insecure.{id}={}\n",
            if p.insecure_tls { 1 } else { 0 }
        ));
    }
    out
}

pub fn deserialize_config(state: &mut AppState, raw: &str) -> bool {
    let mut lines = raw.lines();
    let Some(header) = lines.next() else {
        return false;
    };
    if header.trim() != "MODCHAT_CFG_V1" {
        return false;
    }
    for line in lines {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "provider" => state.active_provider = ProviderKind::from_id(v.trim()),
            "transport" => state.transport = TransportMode::from_str(v.trim()),
            "temp_tenths" => {
                if let Ok(t) = v.trim().parse::<u8>() {
                    state.temp_tenths = t.min(20);
                }
            }
            "max_tokens" => {
                if let Ok(m) = v.trim().parse::<u32>() {
                    state.max_tokens = m.clamp(64, 8192);
                }
            }
            key if key.starts_with("url.") => {
                let p = ProviderKind::from_id(&key[4..]);
                state.profiles[p as usize].url = unescape_field(v);
            }
            key if key.starts_with("model.") => {
                let p = ProviderKind::from_id(&key[6..]);
                state.profiles[p as usize].model = unescape_field(v);
            }
            key if key.starts_with("insecure.") => {
                let p = ProviderKind::from_id(&key[9..]);
                state.profiles[p as usize].insecure_tls = v.trim() == "1";
            }
            _ => {}
        }
    }
    true
}

pub fn serialize_history(state: &AppState) -> String {
    let mut out = String::from("MODCHAT_HIST_V1\n");
    out.push_str(&format!("ACTIVE|{}\n", state.active_conv));
    for conv in &state.conversations {
        out.push_str(&format!(
            "CONV|{}|{}|{}|{}|{}\n",
            conv.id,
            conv.provider.id(),
            conv.preset_idx,
            escape_field(&conv.title),
            escape_field(&conv.system_prompt)
        ));
        for msg in &conv.messages {
            out.push_str(&format!(
                "MSG|{}|{}|{}|{}\n",
                msg.role.as_str(),
                escape_field(&msg.model_tag),
                escape_field(&msg.meta_tag),
                escape_field(&msg.content)
            ));
        }
    }
    out
}

pub fn deserialize_history(state: &mut AppState, raw: &str) -> bool {
    let mut lines = raw.lines();
    let Some(header) = lines.next() else {
        return false;
    };
    if header.trim() != "MODCHAT_HIST_V1" {
        return false;
    }
    let mut convs: Vec<Conversation> = Vec::new();
    let mut active_idx = 0usize;
    let mut max_id = 0u32;

    for line in lines {
        let parts: Vec<&str> = line.split('|').collect();
        match parts.first().copied() {
            Some("ACTIVE") if parts.len() >= 2 => {
                if let Ok(idx) = parts[1].parse::<usize>() {
                    active_idx = idx;
                }
            }
            Some("CONV") if parts.len() >= 6 => {
                let id = parts[1].parse::<u32>().unwrap_or(max_id + 1);
                max_id = max_id.max(id);
                let provider = ProviderKind::from_id(parts[2]);
                let preset_idx = parts[3]
                    .parse::<usize>()
                    .unwrap_or(0)
                    .min(SYSTEM_PRESETS.len() - 1);
                let title = unescape_field(parts[4]);
                let system_prompt = unescape_field(parts[5]);
                convs.push(Conversation {
                    id,
                    title,
                    provider,
                    preset_idx,
                    system_prompt,
                    messages: Vec::new(),
                });
            }
            Some("MSG") if parts.len() >= 5 => {
                if let Some(last) = convs.last_mut() {
                    last.messages.push(ChatMessage {
                        role: Role::from_str(parts[1]),
                        model_tag: unescape_field(parts[2]),
                        meta_tag: unescape_field(parts[3]),
                        content: unescape_field(parts[4]),
                    });
                }
            }
            _ => {}
        }
    }
    if convs.is_empty() {
        return false;
    }
    state.conversations = convs;
    state.active_conv = active_idx.min(state.conversations.len() - 1);
    state.next_conv_id = max_id.saturating_add(1).max(1);
    state.sync_provider_from_active_conv();
    true
}

// ---------------------------------------------------------------------------
// Comprehensive Host Unit Tests (`cargo test`)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::pretty_json;
    use crate::layout::{
        parse_message_blocks, truncate_ellipsis, wrap_words, Hit, Layout, MessageBlock, WIN_H,
        WIN_W,
    };

    #[test]
    fn json_parser_handles_escapes_surrogates_pretty_and_depth_limit() {
        let raw = r#"{"ok":true,"n":42,"msg":"line1\n\"quoted\"\t\uD83D\uDE80","arr":[null,false,1.5]}"#;
        let val = parse_json(raw).expect("valid json");
        assert_eq!(val.get("ok"), Some(&crate::json::JsonValue::Bool(true)));
        assert_eq!(val.get("n").and_then(|v| v.as_u64()), Some(42));
        assert_eq!(
            val.get("msg").and_then(|v| v.as_str()),
            Some("line1\n\"quoted\"\t🚀")
        );
        let pretty = pretty_json(&val);
        assert!(pretty.contains("\"msg\": \"line1\\n\\\"quoted\\\"\\t🚀\""));
        assert_eq!(parse_json(&pretty).unwrap(), val);

        // Deeply nested JSON must error safely rather than overflowing the stack.
        let deep = format!("{}{}", "[".repeat(40), "]".repeat(40));
        assert!(parse_json(&deep).is_err());
    }

    #[test]
    fn openai_and_llamacpp_request_json_builds_valid_schema() {
        let mut st = AppState::new_with_starters();
        st.set_provider(ProviderKind::OpenAi);
        st.temp_tenths = 12; // 1.2
        st.max_tokens = 2048;

        let body = build_chat_request_json(&st, st.current_conv());
        let parsed = parse_json(&body).expect("generated OpenAI JSON must parse");
        assert_eq!(
            parsed.get("model").and_then(|v| v.as_str()),
            Some("gpt-4o-mini")
        );
        assert_eq!(
            parsed.get("max_tokens").and_then(|v| v.as_u64()),
            Some(2048)
        );
        assert!(body.contains("\"temperature\":1.2"));
        let msgs = parsed.get("messages").and_then(|m| m.as_array()).unwrap();
        assert_eq!(msgs[0].get("role").and_then(|v| v.as_str()), Some("system"));
        assert_eq!(msgs[1].get("role").and_then(|v| v.as_str()), Some("user"));
        assert_eq!(
            msgs[2].get("role").and_then(|v| v.as_str()),
            Some("assistant")
        );
    }

    #[test]
    fn gemini_request_json_and_wire_headers_mask_api_key() {
        let mut st = AppState::new_with_starters();
        st.set_provider(ProviderKind::Gemini);
        st.active_profile_mut().api_key = String::from("AIzaSyTestSecretKey9876");

        let body = build_chat_request_json(&st, st.current_conv());
        let parsed = parse_json(&body).expect("generated Gemini JSON must parse");
        assert!(parsed
            .get("system_instruction")
            .and_then(|s| s.get("parts"))
            .and_then(|p| p.get_idx(0))
            .and_then(|p0| p0.get("text"))
            .and_then(|t| t.as_str())
            .is_some());
        let contents = parsed.get("contents").and_then(|c| c.as_array()).unwrap();
        assert_eq!(contents[0].get("role").and_then(|v| v.as_str()), Some("user"));
        assert_eq!(contents[1].get("role").and_then(|v| v.as_str()), Some("model"));

        let (url, masked_wire) =
            build_http_wire_request(st.active_profile(), &body, true).expect("wire request");
        assert!(url.https);
        assert_eq!(url.host, "generativelanguage.googleapis.com");
        assert_eq!(
            url.path,
            "/v1beta/models/gemini-2.5-flash:generateContent"
        );
        assert!(masked_wire.contains("x-goog-api-key: sk-••••9876\r\n"));
        assert!(!masked_wire.contains("AIzaSyTestSecretKey9876"));

        let (_, real_wire) =
            build_http_wire_request(st.active_profile(), &body, false).expect("real wire");
        assert!(real_wire.contains("x-goog-api-key: AIzaSyTestSecretKey9876\r\n"));
    }

    #[test]
    fn provider_response_parsers_decode_openai_llamacpp_gemini_and_errors() {
        let oai = r#"{"model":"gpt-4o-mini","choices":[{"message":{"role":"assistant","content":"Hello from OpenAI!"}}],"usage":{"prompt_tokens":12,"completion_tokens":5,"total_tokens":17}}"#;
        let p1 = parse_provider_response(ProviderKind::OpenAi, 200, oai).unwrap();
        assert_eq!(p1.text, "Hello from OpenAI!");
        assert_eq!(p1.prompt_tokens, Some(12));
        assert_eq!(p1.completion_tokens, Some(5));
        assert_eq!(p1.total_tokens, Some(17));

        let llama_legacy = r#"{"content":"Local llama output"}"#;
        let p2 = parse_provider_response(ProviderKind::LlamaCpp, 200, llama_legacy).unwrap();
        assert_eq!(p2.text, "Local llama output");

        let gem = r#"{"candidates":[{"content":{"role":"model","parts":[{"text":"Part 1"},{"text":"Part 2"}]}}],"usageMetadata":{"promptTokenCount":20,"candidatesTokenCount":9,"totalTokenCount":29},"modelVersion":"gemini-2.5-flash"}"#;
        let p3 = parse_provider_response(ProviderKind::Gemini, 200, gem).unwrap();
        assert_eq!(p3.text, "Part 1\nPart 2");
        assert_eq!(p3.total_tokens, Some(29));
        assert_eq!(p3.model_reported.as_deref(), Some("gemini-2.5-flash"));

        let err_json = r#"{"error":{"message":"Invalid API key provided"}}"#;
        let err = parse_provider_response(ProviderKind::OpenAi, 401, err_json).unwrap_err();
        assert_eq!(err, "Invalid API key provided");
    }

    #[test]
    fn url_and_ipv4_parsing_handles_local_and_https_endpoints() {
        let u1 = parse_http_url("http://10.0.2.2:8080/v1/chat/completions").unwrap();
        assert!(!u1.https);
        assert_eq!(u1.host, "10.0.2.2");
        assert_eq!(u1.port, 8080);
        assert_eq!(u1.path, "/v1/chat/completions");
        assert_eq!(parse_ipv4(&u1.host), Some([10, 0, 2, 2]));

        let u2 = parse_http_url("https://api.openai.com/v1/chat/completions").unwrap();
        assert!(u2.https);
        assert_eq!(u2.port, 443);
        assert_eq!(parse_ipv4(&u2.host), None);

        assert!(parse_http_url("ftp://example.com").is_none());
        assert!(parse_http_url("http://bad:99999/test").is_none());
    }

    #[test]
    fn offline_demo_synthesizes_wire_valid_replies_and_handles_math() {
        let mut st = AppState::new_with_starters();
        st.set_provider(ProviderKind::Gemini);
        let p = st.push_user_prompt("What is 32 * 16?").unwrap();
        st.finish_demo_reply(&p);

        let last = st.current_conv().last_assistant_reply().unwrap();
        assert!(last.contains("512"));
        // Verify the synthetic raw JSON response round-trips through the real Gemini parser!
        let parsed = parse_provider_response(ProviderKind::Gemini, 200, &st.last_response_raw)
            .expect("synthetic Gemini JSON must parse");
        assert_eq!(parsed.text, last);
    }

    #[test]
    fn config_and_history_persistence_round_trip_with_escapes() {
        let mut st = AppState::new_with_starters();
        st.set_provider(ProviderKind::Gemini);
        st.transport = TransportMode::LiveHttp;
        st.temp_tenths = 14;
        st.max_tokens = 2048;
        st.active_profile_mut().insecure_tls = true;
        let prompt = st
            .push_user_prompt("Test pipe | backslash \\ and\nnewline")
            .unwrap();
        st.finish_demo_reply(&prompt);

        let cfg_raw = serialize_config(&st);
        let hist_raw = serialize_history(&st);

        let mut restored = AppState::new_with_starters();
        assert!(deserialize_config(&mut restored, &cfg_raw));
        assert!(deserialize_history(&mut restored, &hist_raw));

        assert_eq!(restored.active_provider, ProviderKind::Gemini);
        assert_eq!(restored.transport, TransportMode::LiveHttp);
        assert_eq!(restored.temp_tenths, 14);
        assert_eq!(restored.max_tokens, 2048);
        assert!(restored.profiles[ProviderKind::Gemini as usize].insecure_tls);
        assert_eq!(restored.conversations.len(), st.conversations.len());
        let last_user = restored
            .current_conv()
            .messages
            .iter()
            .rev()
            .find(|m| m.role == Role::User)
            .unwrap();
        assert_eq!(last_user.content, "Test pipe | backslash \\ and\nnewline");

        // Corrupt files are rejected cleanly without panicking.
        assert!(!deserialize_config(&mut restored, "GARBAGE"));
        assert!(!deserialize_history(&mut restored, "CORRUPT\nLINE"));
    }

    #[test]
    fn conversation_lifecycle_editing_and_utf8_cursor_safety() {
        let mut st = AppState::new_with_starters();
        let start_count = st.conversations.len();
        st.new_conversation();
        assert_eq!(st.conversations.len(), start_count + 1);
        assert_eq!(st.active_conv, 0);

        // UTF-8 safe typing, cursor move, and backspace (including Korean Hangul)
        assert!(st.paste_text_active("안녕 Rust"));
        assert_eq!(st.composer, "안녕 Rust");
        assert!(st.move_cursor_active(-5));
        assert!(st.backspace_active());
        assert_eq!(st.composer, "안 Rust");
        assert!(st.delete_active());
        assert_eq!(st.composer, "안Rust");

        st.apply_preset(2);
        assert_eq!(st.current_conv().preset_idx, 2);
        assert_eq!(st.current_conv().system_prompt, SYSTEM_PRESETS[2].prompt);

        st.delete_conversation(0);
        assert_eq!(st.conversations.len(), start_count);
    }

    #[test]
    fn markdown_block_parser_separates_prose_and_fenced_code() {
        let msg = "Intro line with several words that wrap cleanly.\n```rust\nlet x = 42;\n```\nOutro.";
        let blocks = parse_message_blocks(msg, 24, 40);
        assert_eq!(blocks.len(), 3);
        match &blocks[0] {
            MessageBlock::Prose(lines) => assert!(lines.len() >= 2),
            _ => panic!("expected prose"),
        }
        match &blocks[1] {
            MessageBlock::Code { lang, lines } => {
                assert_eq!(lang, "rust");
                assert_eq!(lines, &vec![String::from("let x = 42;")]);
            }
            _ => panic!("expected code block"),
        }
        assert_eq!(wrap_words("hello world", 5), vec!["hello", "world"]);
    }

    #[test]
    fn layout_bounds_and_hit_testing_are_consistent() {
        let lay = Layout::compute();
        let bounds = gui_core::Rect::from_xywh(0, 0, WIN_W as i32, WIN_H as i32);
        // Verify critical rects sit inside the window and hit-test cleanly.
        for r in [
            lay.toolbar,
            lay.sidebar,
            lay.chat_feed,
            lay.composer,
            lay.send_btn,
            lay.status_bar,
            lay.quick_chips[0],
            lay.quick_chips[1],
            lay.quick_chips[2],
            lay.tabs[0],
            lay.tabs[1],
            lay.tabs[2],
            lay.diag_card,
            lay.insp_body,
        ] {
            assert!(r.left >= bounds.left && r.right <= bounds.right);
            assert!(r.top >= bounds.top && r.bottom <= bounds.bottom);
            assert!(!r.is_empty());
        }

        // Exact click hits
        assert_eq!(
            lay.hit_test(lay.tabs[1].left + 10, lay.tabs[1].top + 10, Tab::Chat, 3, Some(0)),
            Some(Hit::Tab(Tab::Endpoints))
        );
        assert_eq!(
            lay.hit_test(
                lay.quick_chips[0].left + 20,
                lay.quick_chips[0].top + 10,
                Tab::Chat,
                3,
                Some(0)
            ),
            Some(Hit::QuickChip(0))
        );
        assert_eq!(
            lay.hit_test(
                lay.send_btn.left + 10,
                lay.send_btn.top + 10,
                Tab::Chat,
                3,
                Some(0)
            ),
            Some(Hit::SendBtn)
        );
        assert_eq!(
            lay.hit_test(
                lay.test_endpoint.left + 10,
                lay.test_endpoint.top + 10,
                Tab::Endpoints,
                3,
                Some(0)
            ),
            Some(Hit::TestEndpoint)
        );
        assert_eq!(
            lay.hit_test(
                lay.insp_sub_tabs[2].left + 10,
                lay.insp_sub_tabs[2].top + 10,
                Tab::Inspector,
                3,
                Some(0)
            ),
            Some(Hit::InspectorSub(InspectorSubTab::Trace))
        );
    }

    #[test]
    fn live_reply_error_handling_probe_urls_and_inspector_views() {
        let mut st = AppState::new_with_starters();
        st.step_temperature(3);
        assert_eq!(st.temp_tenths, 10);
        st.step_max_tokens(true);
        assert_eq!(st.max_tokens, 2048);

        // Probe URLs for each provider
        st.set_provider(ProviderKind::LlamaCpp);
        let (p1, req1) = build_http_probe_request(st.active_profile(), true).unwrap();
        assert_eq!(p1.path, "/v1/models");
        assert!(req1.starts_with("GET /v1/models HTTP/1.1"));

        st.set_provider(ProviderKind::Gemini);
        let (p2, _) = build_http_probe_request(st.active_profile(), true).unwrap();
        assert_eq!(p2.path, "/v1beta/models");

        // Live transport error appends an Error bubble safely
        st.apply_live_reply(0, 5000, "", Some("network request timed out"));
        assert_eq!(st.current_conv().messages.last().unwrap().role, Role::Error);
        assert!(st.status_is_error);

        // Inspector views render cleanly across all 3 subtabs
        st.inspector_sub = InspectorSubTab::Request;
        assert!(st.build_inspector_text().contains("POST /v1beta/models/"));
        st.inspector_sub = InspectorSubTab::Response;
        assert!(st.build_inspector_text().contains("network request timed out"));
        st.inspector_sub = InspectorSubTab::Trace;
        assert!(st.build_inspector_text().contains("[ERR]"));
        assert_eq!(truncate_ellipsis("ModChat AI Desktop", 10), "ModChat...");
    }
}
