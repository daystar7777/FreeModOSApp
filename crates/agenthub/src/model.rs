//! Core domain models, 6 AI provider profiles, 4 system presets, 12 CLI/Desktop agents,
//! local MCP server registry, and volatile secret zeroization for AgentHub.

use alloc::string::String;
use alloc::vec::Vec;

/// Volatile-zeroize raw byte slice so secrets are scrubbed from heap memory before release.
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        unsafe {
            core::ptr::write_volatile(b, 0);
        }
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

/// Volatile-zeroize and clear a `String` containing an API key or auth header.
pub fn zeroize_string(s: &mut String) {
    unsafe {
        let bytes = s.as_bytes_mut();
        zeroize_bytes(bytes);
    }
    s.clear();
}

/// Fixed mask rendered on screen and in redacted previews (NEVER exposes key length or chars).
pub const KEY_MASK_DISPLAY: &str = "********";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderKind {
    OllamaLocal,
    OpenAi,
    Anthropic,
    Gemini,
    OpenRouter,
    CustomOpenAi,
}

impl ProviderKind {
    pub const ALL: [Self; 6] = [
        Self::OllamaLocal,
        Self::OpenAi,
        Self::Anthropic,
        Self::Gemini,
        Self::OpenRouter,
        Self::CustomOpenAi,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::OllamaLocal => 0,
            Self::OpenAi => 1,
            Self::Anthropic => 2,
            Self::Gemini => 3,
            Self::OpenRouter => 4,
            Self::CustomOpenAi => 5,
        }
    }

    pub const fn from_index(i: usize) -> Self {
        match i % 6 {
            0 => Self::OllamaLocal,
            1 => Self::OpenAi,
            2 => Self::Anthropic,
            3 => Self::Gemini,
            4 => Self::OpenRouter,
            _ => Self::CustomOpenAi,
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "ollama" => Some(Self::OllamaLocal),
            "openai" => Some(Self::OpenAi),
            "anthropic" => Some(Self::Anthropic),
            "gemini" => Some(Self::Gemini),
            "openrouter" => Some(Self::OpenRouter),
            "custom" => Some(Self::CustomOpenAi),
            _ => None,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::OllamaLocal => "ollama",
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
            Self::OpenRouter => "openrouter",
            Self::CustomOpenAi => "custom",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::OllamaLocal => "Ollama Local",
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Anthropic Claude",
            Self::Gemini => "Google Gemini",
            Self::OpenRouter => "OpenRouter",
            Self::CustomOpenAi => "Custom OpenAI-Compat",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::OllamaLocal => "Ollama",
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Claude",
            Self::Gemini => "Gemini",
            Self::OpenRouter => "OpenRouter",
            Self::CustomOpenAi => "Custom",
        }
    }

    pub const fn default_url(self) -> &'static str {
        match self {
            Self::OllamaLocal => "http://127.0.0.1:11434/api/chat",
            Self::OpenAi => "https://api.openai.com/v1/chat/completions",
            Self::Anthropic => "https://api.anthropic.com/v1/messages",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions",
            Self::OpenRouter => "https://openrouter.ai/api/v1/chat/completions",
            Self::CustomOpenAi => "http://10.0.2.2:8080/v1/chat/completions",
        }
    }

    pub const fn models(self) -> &'static [&'static str] {
        match self {
            Self::OllamaLocal => &[
                "qwen2.5-coder:7b",
                "llama3.2:3b",
                "deepseek-r1:8b",
                "gemma3:4b",
            ],
            Self::OpenAi => &["gpt-4o-mini", "gpt-4.1", "o4-mini", "gpt-4o"],
            Self::Anthropic => &[
                "claude-sonnet-4-20250514",
                "claude-3-7-sonnet",
                "claude-3-5-haiku",
            ],
            Self::Gemini => &["gemini-2.5-flash", "gemini-2.5-pro", "gemini-2.0-flash"],
            Self::OpenRouter => &[
                "anthropic/claude-sonnet-4",
                "openai/gpt-4o-mini",
                "google/gemini-2.5-flash",
                "deepseek/deepseek-r1",
            ],
            Self::CustomOpenAi => &[
                "local-model",
                "qwen2.5-coder-7b-instruct",
                "mistral-nemo-12b",
            ],
        }
    }

    pub const fn default_model(self) -> &'static str {
        self.models()[0]
    }

    pub const fn requires_key(self) -> bool {
        matches!(
            self,
            Self::OpenAi | Self::Anthropic | Self::Gemini | Self::OpenRouter
        )
    }

    pub const fn auth_header_label(self) -> &'static str {
        match self {
            Self::OllamaLocal => "(local no-auth)",
            Self::OpenAi | Self::OpenRouter | Self::CustomOpenAi => "Authorization: Bearer",
            Self::Anthropic => "x-api-key",
            Self::Gemini => "Authorization: Bearer / x-goog-api-key",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProviderProfile {
    pub kind: ProviderKind,
    pub endpoint_url: String,
    pub model: String,
    pub model_idx: usize,
    /// SECRET: NEVER expose in semantic tree, UI text, status bar, logs, or exported files!
    pub api_key: String,
    pub timeout_sec: u16,
    pub verify_tls: bool,
}

impl Drop for ProviderProfile {
    fn drop(&mut self) {
        zeroize_string(&mut self.api_key);
    }
}

impl ProviderProfile {
    pub fn default_for(kind: ProviderKind) -> Self {
        Self {
            kind,
            endpoint_url: String::from(kind.default_url()),
            model: String::from(kind.default_model()),
            model_idx: 0,
            api_key: String::new(),
            timeout_sec: 5,
            verify_tls: true,
        }
    }

    pub fn has_key(&self) -> bool {
        !self.api_key.is_empty()
    }

    pub fn set_api_key(&mut self, new_key: &str) {
        zeroize_string(&mut self.api_key);
        self.api_key.push_str(new_key.trim());
    }

    pub fn clear_api_key(&mut self) {
        zeroize_string(&mut self.api_key);
    }

    pub fn cycle_model(&mut self, delta: isize) {
        let list = self.kind.models();
        if list.is_empty() {
            return;
        }
        let len = list.len() as isize;
        let next = ((self.model_idx as isize + delta) % len + len) % len;
        self.model_idx = next as usize;
        self.model = String::from(list[self.model_idx]);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemPreset {
    CodingAgent,
    Architect,
    Translator,
    DocsWriter,
}

impl SystemPreset {
    pub const ALL: [Self; 4] = [
        Self::CodingAgent,
        Self::Architect,
        Self::Translator,
        Self::DocsWriter,
    ];

    pub const fn from_index(i: usize) -> Self {
        match i % 4 {
            0 => Self::CodingAgent,
            1 => Self::Architect,
            2 => Self::Translator,
            _ => Self::DocsWriter,
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "coding" => Some(Self::CodingAgent),
            "architect" => Some(Self::Architect),
            "translator" => Some(Self::Translator),
            "docs" => Some(Self::DocsWriter),
            _ => None,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::CodingAgent => "coding",
            Self::Architect => "architect",
            Self::Translator => "translator",
            Self::DocsWriter => "docs",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::CodingAgent => "Coding Agent",
            Self::Architect => "Architect",
            Self::Translator => "Translator",
            Self::DocsWriter => "Docs Writer",
        }
    }

    pub const fn prompt(self) -> &'static str {
        match self {
            Self::CodingAgent => {
                "You are a concise bilingual (Korean/English) Rust & FreeModOS coding agent. Provide safe no_std code, cite attached [source:path] files, and never expose secrets."
            }
            Self::Architect => {
                "You are a systems software architect. Break tasks into modules, data formats, security boundaries, and deterministic verification plans. Cite [source:path] when RAG context is attached."
            }
            Self::Translator => {
                "You are a technical Korean <-> English translator. Preserve code identifiers, CLI flags, file paths, and [source:path] citations accurately."
            }
            Self::DocsWriter => {
                "You are a technical documentation writer producing clean Markdown specs, README sections, and checklists with [source:path] references."
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsgRole {
    User,
    Assistant,
}

impl MsgRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Self::User => "USER",
            Self::Assistant => "AI",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: MsgRole,
    pub content: String,
    pub provider_tag: String,
    pub model_tag: String,
    pub citations: Vec<String>,
    pub is_live: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendMode {
    OfflineRag,
    LiveApi,
}

impl SendMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::OfflineRag => "Offline RAG",
            Self::LiveApi => "Live API",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RagDoc {
    pub path: String,
    pub title: String,
    pub content: String,
    pub builtin: bool,
    pub chunk_count: usize,
}

#[derive(Debug, Clone)]
pub struct RagChunk {
    pub doc_idx: usize,
    pub doc_path: String,
    pub doc_title: String,
    pub chunk_id: usize,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct RagHit {
    pub doc_idx: usize,
    pub doc_path: String,
    pub doc_title: String,
    pub chunk_id: usize,
    pub score: u32,
    pub snippet: String,
    pub citation: String,
}

pub const PRELOADED_DOCS: [(&str, &str, &str); 3] = [
    (
        "/home/docs/freemodos_architecture.md",
        "FreeModOS Native App & uitk Architecture",
        "# FreeModOS Native uitk Architecture\n\
        FreeModOS runs bare-metal x86_64-unknown-none GUI apps using `uitk`, `gui-core`, and `userlib`.\n\
        Every app enforces `#![deny(clippy::float_arithmetic)]` (zero-float integer layout & scoring) and heap-boxes state for 64 KiB user stack safety.\n\
        OS-Native Semantic UI publishes up to 96 labeled nodes via `app-semantic` (`fmos-bus ui-tree` / `ui-act`), enabling reliable automation and keyboard-first accessibility.\n\
        Packages are distributed as `.fmp` archives with hybrid Ed25519 + ML-DSA-65 post-quantum signatures.\n\
        한국어 요약: FreeModOS 네이티브 앱은 `no_std + alloc`, 무부동소수점, 64 KiB 스택 안전, 하이브리드 Ed25519+ML-DSA-65 서명과 OS 네이티브 시멘틱 UI를 표준으로 채택합니다.",
    ),
    (
        "/home/docs/upget_and_ai_agents.md",
        "UpGet Upstream AI Agents & Launcher Guide",
        "# UpGet & Local AI Agent Ecosystem\n\
        UpGet installs upstream CLI & Desktop AI tools under `/home/apps-upstream/<slug>` while native packages install under `/home/apps/<id>`.\n\
        Supported CLI agents include Claude Code (`pkg install up-claude-code`), OpenAI Codex CLI (`pkg install up-codex-cli`), Gemini CLI (`pkg install up-gemini-cli`), OpenCode, Aider, and Goose.\n\
        Desktop & daemon AI workspaces include Ollama (`http://127.0.0.1:11434`), Claude Desktop, Cherry Studio, Jan, plus native FreeModOS apps CraftStudio and ModChat.\n\
        Launch native ELFs directly, Windows PE desktop apps via `/bin/peldr.elf`, and CLI agents inside `/bin/term.elf`.\n\
        한국어 요약: UpGet과 `pkg install up-...` 명령으로 CLI/데스크톱 AI 에이전트를 설치하고 AgentHub에서 자동 감지 및 원클릭 실행할 수 있습니다.",
    ),
    (
        "/home/docs/mcp_and_byok_security.md",
        "MCP Tool Registry & Zero-Leak BYOK Security",
        "# MCP Tool Registry & Zero-Leak BYOK Policy\n\
        AgentHub inspects local Model Context Protocol (MCP) tools including `fmos-bus` (semantic desktop control), `mdok-mcp` (Markdown/PDF rendering), `filesystem` (sandboxed `/home` VFS), and `agenthub-rag` (local BM25 search).\n\
        Zero-Leak BYOK Security Invariant: API keys MUST use `Role::Password` + `ST_SECRET` with an empty semantic value `\"\"`, display only `********` on screen, NEVER appear in `workspace.agent.json`, `chat.md`, `chat.pdf`, or status bars, and be volatile-zeroized on clear or drop.\n\
        한국어 요약: 모든 BYOK API 키는 화면(`********`), 시멘틱 트리(`ST_SECRET`), 내보내기 파일 및 로그에서 완전히 마스킹되며 삭제 시 메모리에서 volatile 제로화됩니다.",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentKind {
    Cli,
    DesktopPe,
    NativeElf,
}

impl AgentKind {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Cli => "CLI",
            Self::DesktopPe => "Desktop",
            Self::NativeElf => "Native",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentFilter {
    All,
    Installed,
    Cli,
    Desktop,
}

impl AgentFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Installed, Self::Cli, Self::Desktop];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Installed => "Installed",
            Self::Cli => "CLI",
            Self::Desktop => "Desktop",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AgentEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub slug: &'static str,
    pub pkg_name: &'static str,
    pub kind: AgentKind,
    pub default_bin: &'static str,
    pub summary: &'static str,
    pub installed: bool,
    pub resolved_path: String,
    pub resolved_cwd: String,
}

impl AgentEntry {
    pub fn catalog() -> Vec<Self> {
        let defs: [(
            &'static str,
            &'static str,
            &'static str,
            &'static str,
            AgentKind,
            &'static str,
            &'static str,
        ); 12] = [
            (
                "claude-code",
                "Claude Code",
                "claude-code",
                "up-claude-code",
                AgentKind::Cli,
                "claude",
                "Anthropic terminal coding agent (CLI)",
            ),
            (
                "codex-cli",
                "OpenAI Codex CLI",
                "codex-cli",
                "up-codex-cli",
                AgentKind::Cli,
                "codex",
                "OpenAI autonomous terminal coding CLI",
            ),
            (
                "gemini-cli",
                "Gemini CLI",
                "gemini-cli",
                "up-gemini-cli",
                AgentKind::Cli,
                "gemini",
                "Google Gemini terminal & MCP agent",
            ),
            (
                "opencode",
                "OpenCode",
                "opencode",
                "up-opencode",
                AgentKind::Cli,
                "opencode",
                "Multi-provider TUI coding agent",
            ),
            (
                "aider",
                "Aider",
                "aider",
                "up-aider",
                AgentKind::Cli,
                "aider",
                "Git-aware AI pair programming CLI",
            ),
            (
                "goose",
                "Goose",
                "goose",
                "up-goose",
                AgentKind::Cli,
                "goose",
                "Extensible MCP developer agent CLI",
            ),
            (
                "ollama",
                "Ollama",
                "ollama",
                "up-ollama",
                AgentKind::Cli,
                "ollama",
                "Local LLM runtime (127.0.0.1:11434)",
            ),
            (
                "claude-desktop",
                "Claude Desktop",
                "claude-desktop",
                "up-claude-desktop",
                AgentKind::DesktopPe,
                "claude-desktop.exe",
                "Anthropic desktop client & MCP host",
            ),
            (
                "cherrystudio",
                "Cherry Studio",
                "cherry-studio",
                "up-cherrystudio",
                AgentKind::DesktopPe,
                "cherry-studio.exe",
                "Multi-provider desktop LLM & RAG studio",
            ),
            (
                "jan",
                "Jan",
                "jan",
                "up-jan",
                AgentKind::DesktopPe,
                "jan.exe",
                "Offline-first local AI desktop assistant",
            ),
            (
                "craftstudio",
                "CraftStudio",
                "craftstudio",
                "craftstudio",
                AgentKind::NativeElf,
                "bin/craftstudio.elf",
                "FreeModOS native prompt pipeline & scaffold",
            ),
            (
                "modchat",
                "ModChat",
                "modchat",
                "modchat",
                AgentKind::NativeElf,
                "bin/modchat.elf",
                "FreeModOS native AI chat & wire inspector",
            ),
        ];

        defs.iter()
            .map(|&(id, name, slug, pkg_name, kind, default_bin, summary)| Self {
                id,
                name,
                slug,
                pkg_name,
                kind,
                default_bin,
                summary,
                installed: false,
                resolved_path: String::new(),
                resolved_cwd: String::from("/home"),
            })
            .collect()
    }

    pub fn install_cmd(&self) -> String {
        alloc::format!("pkg install {}", self.pkg_name)
    }
}

#[derive(Debug, Clone)]
pub struct McpServerEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub transport: &'static str,
    pub endpoint: &'static str,
    pub tools: &'static [&'static str],
    pub description: &'static str,
    pub enabled: bool,
    pub detected: bool,
}

impl McpServerEntry {
    pub fn defaults() -> Vec<Self> {
        alloc::vec![
            Self {
                id: "fmos-bus",
                name: "fmos-bus",
                transport: "ipc-bus",
                endpoint: "/bin/fmos-bus.elf",
                tools: &["ui-tree", "ui-act", "window-list", "clipboard"],
                description: "FreeModOS OS-Native Semantic UI automation & window bus",
                enabled: true,
                detected: true,
            },
            Self {
                id: "mdok-mcp",
                name: "mdok-mcp",
                transport: "stdio-pe",
                endpoint: "/home/apps/mdok/app/mdok-mcp.exe",
                tools: &["open_doc", "render_md", "export_pdf", "outline"],
                description: "Markdown & PDF document inspection MCP server",
                enabled: true,
                detected: false,
            },
            Self {
                id: "filesystem",
                name: "filesystem",
                transport: "vfs-sandbox",
                endpoint: "/home",
                tools: &["list_dir", "read_file", "write_export", "stat_path"],
                description: "Sandboxed /home filesystem bridge (home-files cap)",
                enabled: true,
                detected: true,
            },
            Self {
                id: "agenthub-rag",
                name: "agenthub-rag",
                transport: "in-process",
                endpoint: "builtin://rag-bm25",
                tools: &["index_home", "bm25_search", "cite_top3"],
                description: "Zero-float integer BM25 local knowledge retriever",
                enabled: true,
                detected: true,
            },
            Self {
                id: "upget-bridge",
                name: "upget-bridge",
                transport: "launcher-ipc",
                endpoint: "/home/apps-upstream",
                tools: &["scan_agents", "launch_agent", "pkg_install_hint"],
                description: "UpGet upstream & native FreeModOS agent launcher bridge",
                enabled: true,
                detected: false,
            },
        ]
    }
}

pub const QUICK_PROMPTS: [&str; 3] = [
    "FreeModOS 시멘틱 UI와 Zero-Leak BYOK 요약해줘",
    "Review Rust no_std 64 KiB stack safety checklist",
    "UpGet CLI 에이전트 설치 및 MCP 도구 설명",
];
