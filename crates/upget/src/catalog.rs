//! Complete catalog of 25 official upstream vendor recipes for UpGet.
//!
//! Legal & Architectural Invariant:
//! UpGet NEVER hosts or redistributes third-party copyrighted binaries. Every recipe
//! points strictly to the official vendor HTTPS download URL, shows the official
//! publisher, license, and non-affiliation notice, requires explicit user consent,
//! and installs directly into `/home/apps-upstream/<id>/`.

#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const RECIPE_COUNT: usize = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    All,
    LlmAi,
    Dev3d,
    Browsers,
    Runtimes,
}

impl Category {
    pub const ALL_TABS: [Category; 5] = [
        Category::All,
        Category::LlmAi,
        Category::Dev3d,
        Category::Browsers,
        Category::Runtimes,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::LlmAi => "LLM/AI",
            Self::Dev3d => "Dev/3D",
            Self::Browsers => "Browsers",
            Self::Runtimes => "Runtimes",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::LlmAi => "ai",
            Self::Dev3d => "dev3d",
            Self::Browsers => "internet",
            Self::Runtimes => "runtimes",
        }
    }

    pub const fn matches(self, recipe_cat: Category) -> bool {
        match self {
            Self::All => true,
            other => other as u8 == recipe_cat as u8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TierFilter {
    All,
    Verified,
    RuntimeReady,
    Experimental,
}

impl TierFilter {
    pub const ALL_FILTERS: [TierFilter; 4] = [
        TierFilter::All,
        TierFilter::Verified,
        TierFilter::RuntimeReady,
        TierFilter::Experimental,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All Tiers",
            Self::Verified => "Verified",
            Self::RuntimeReady => "Runtime Ready",
            Self::Experimental => "Experimental",
        }
    }

    pub const fn matches(self, tier: CompatTier) -> bool {
        match self {
            Self::All => true,
            Self::Verified => matches!(tier, CompatTier::Verified),
            Self::RuntimeReady => matches!(tier, CompatTier::RuntimeReady),
            Self::Experimental => matches!(tier, CompatTier::Experimental),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompatTier {
    Verified,
    RuntimeReady,
    Experimental,
}

impl CompatTier {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Verified => "Verified on FreeModOS",
            Self::RuntimeReady => "Runtime Ready",
            Self::Experimental => "Experimental",
        }
    }

    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::Verified => "Verified",
            Self::RuntimeReady => "Ready",
            Self::Experimental => "Exp",
        }
    }

    pub const fn json_key(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::RuntimeReady => "runtime-ready",
            Self::Experimental => "experimental",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageKind {
    Zip,
    TarGz,
    Crx3,
    Omaha4Crx3,
    Exe,
    Msi,
    LocalOrPortal,
}

impl PackageKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP Archive",
            Self::TarGz => "TAR.GZ Archive",
            Self::Crx3 => "CRX3 Offline Package",
            Self::Omaha4Crx3 => "Omaha4 CRX3 Package",
            Self::Exe => "Win64 EXE",
            Self::Msi => "Windows MSI",
            Self::LocalOrPortal => "Vendor Portal / Local",
        }
    }

    pub const fn json_key(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::TarGz => "targz",
            Self::Crx3 => "crx3",
            Self::Omaha4Crx3 => "omaha4-crx3",
            Self::Exe => "exe",
            Self::Msi => "msi",
            Self::LocalOrPortal => "local-or-portal",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunnerKind {
    Peldr,
    MsiExec,
    Node,
    Python,
    RuntimeLib,
}

impl RunnerKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Peldr => "/bin/peldr.elf",
            Self::MsiExec => "/bin/msiexec.elf",
            Self::Node => "Node.js via peldr",
            Self::Python => "Python via peldr",
            Self::RuntimeLib => "Runtime DLL Pack",
        }
    }

    pub const fn json_key(self) -> &'static str {
        match self {
            Self::Peldr => "peldr",
            Self::MsiExec => "msiexec",
            Self::Node => "node",
            Self::Python => "python",
            Self::RuntimeLib => "runtime-lib",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Recipe {
    pub id: &'static str,
    pub title: &'static str,
    pub publisher: &'static str,
    pub license: &'static str,
    pub category: Category,
    pub tier: CompatTier,
    pub version: &'static str,
    pub size_hint_mb: u32,
    pub url: &'static str,
    /// Full 64 lowercase hex SHA-256 when pinned, or `""` for rolling vendor releases.
    pub sha256: &'static str,
    pub cache_filename: &'static str,
    /// Optional secondary package (used by `up-runtime-python` to bundle official `uv`).
    pub secondary_url: &'static str,
    pub secondary_sha256: &'static str,
    pub secondary_filename: &'static str,
    pub pkg_kind: PackageKind,
    pub entry: &'static str,
    pub default_args: &'static str,
    pub runner: RunnerKind,
    pub deps: &'static [&'static str],
    pub notes: &'static str,
    pub local_hint: &'static str,
}

pub static RECIPES: [Recipe; RECIPE_COUNT] = [
    // 1. VS Code
    Recipe {
        id: "up-vscode",
        title: "Visual Studio Code",
        publisher: "Microsoft Corporation",
        license: "Microsoft Software License",
        category: Category::Dev3d,
        tier: CompatTier::Verified,
        version: "1.149+",
        size_hint_mb: 150,
        url: "https://code.visualstudio.com/sha/download?build=stable&os=win32-x64-archive",
        sha256: "",
        cache_filename: "vscode-win32-x64-stable.zip",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Zip,
        entry: "Code.exe",
        default_args: "--disable-gpu",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Microsoft Win64 portable ZIP archive. Launches via peldr with --disable-gpu.",
        local_hint: "VSCode-win32-x64.zip",
    },
    // 2. VSCodium
    Recipe {
        id: "up-vscodium",
        title: "VSCodium",
        publisher: "VSCodium Contributors",
        license: "MIT",
        category: Category::Dev3d,
        tier: CompatTier::Verified,
        version: "1.143.17232",
        size_hint_mb: 221,
        url: "https://github.com/VSCodium/vscodium/releases/download/1.143.17232/VSCodium-win32-x64-1.143.17232.zip",
        sha256: "a1090868af8ac0ac04c22d79fdd02246fa115a78daf38a741d8db06df1753c1d",
        cache_filename: "VSCodium-win32-x64-1.143.17232.zip",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Zip,
        entry: "VSCodium.exe",
        default_args: "--disable-gpu",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Telemetry-free MIT build of VS Code. SHA-256 verified Win64 portable ZIP.",
        local_hint: "VSCodium-win32-x64-1.143.17232.zip",
    },
    // 3. Google Chrome
    Recipe {
        id: "up-chrome",
        title: "Google Chrome",
        publisher: "Google LLC",
        license: "Google Chrome ToS",
        category: Category::Browsers,
        tier: CompatTier::Experimental,
        version: "stable",
        size_hint_mb: 140,
        url: "https://dl.google.com/dl/chrome/install/googlechromestandaloneenterprise64.msi",
        sha256: "",
        cache_filename: "googlechromestandaloneenterprise64.msi",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Msi,
        entry: "chrome.exe",
        default_args: "--disable-gpu",
        runner: RunnerKind::MsiExec,
        deps: &[],
        notes: "Official Google Chrome Enterprise 64-bit MSI. Installed via /bin/msiexec.elf; experimental on FreeModOS.",
        local_hint: "googlechromestandaloneenterprise64.msi",
    },
    // 4. Microsoft Edge
    Recipe {
        id: "up-edge",
        title: "Microsoft Edge",
        publisher: "Microsoft Corporation",
        license: "Microsoft Edge License",
        category: Category::Browsers,
        tier: CompatTier::Experimental,
        version: "stable",
        size_hint_mb: 180,
        url: "https://go.microsoft.com/fwlink/?linkid=2093437",
        sha256: "",
        cache_filename: "MicrosoftEdgeEnterpriseX64.msi",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Msi,
        entry: "msedge.exe",
        default_args: "--disable-gpu",
        runner: RunnerKind::MsiExec,
        deps: &[],
        notes: "Official Microsoft Edge Enterprise 64-bit MSI. Installed via /bin/msiexec.elf; experimental.",
        local_hint: "MicrosoftEdgeEnterpriseX64.msi",
    },
    // 5. Mozilla Firefox
    Recipe {
        id: "up-firefox",
        title: "Mozilla Firefox",
        publisher: "Mozilla Foundation",
        license: "MPL-2.0",
        category: Category::Browsers,
        tier: CompatTier::Experimental,
        version: "latest",
        size_hint_mb: 65,
        url: "https://download.mozilla.org/?product=firefox-latest-ssl&os=win64&lang=en-US",
        sha256: "",
        cache_filename: "Firefox-Setup-win64.exe",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Exe,
        entry: "firefox.exe",
        default_args: "",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Mozilla Firefox Win64 installer via Mozilla HTTPS redirector. Experimental browser mode.",
        local_hint: "Firefox-Setup-win64.exe",
    },
    // 6. Blender 3D
    Recipe {
        id: "up-blender",
        title: "Blender 3D",
        publisher: "Blender Foundation",
        license: "GPL-3.0",
        category: Category::Dev3d,
        tier: CompatTier::RuntimeReady,
        version: "4.3.2",
        size_hint_mb: 386,
        url: "https://download.blender.org/release/Blender4.3/blender-4.3.2-windows-x64.zip",
        sha256: "933a62a770c941e316535f893629ff106ddd2aa5a956f0081ec557439073d4f6",
        cache_filename: "blender-4.3.2-windows-x64.zip",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Zip,
        entry: "blender-4.3.2-windows-x64/blender.exe",
        default_args: "",
        runner: RunnerKind::Peldr,
        deps: &["up-runtime-mesa"],
        notes: "Official Blender 4.3.2 Win64 portable ZIP with SHA-256 verification. Requires Mesa/DXVK runtime.",
        local_hint: "blender-4.3.2-windows-x64.zip",
    },
    // 7. Godot Engine
    Recipe {
        id: "up-godot",
        title: "Godot Engine",
        publisher: "Godot Engine Contributors",
        license: "MIT",
        category: Category::Dev3d,
        tier: CompatTier::RuntimeReady,
        version: "4.8-stable",
        size_hint_mb: 67,
        url: "https://github.com/godotengine/godot/releases/download/4.8-stable/Godot_v4.8-stable_win64.exe.zip",
        sha256: "a7e86c1dcbf8a1846f5f26c3d35a2bdd222459b5fc74c52f13f4422941e38001",
        cache_filename: "Godot_v4.8-stable_win64.exe.zip",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Zip,
        entry: "Godot_v4.8-stable_win64.exe",
        default_args: "",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Godot Engine 4.8-stable MIT Win64 single-binary ZIP with pinned SHA-256.",
        local_hint: "Godot_v4.8-stable_win64.exe.zip",
    },
    // 8. LibreSprite
    Recipe {
        id: "up-libresprite",
        title: "LibreSprite",
        publisher: "LibreSprite Contributors",
        license: "GPL-2.0",
        category: Category::Dev3d,
        tier: CompatTier::RuntimeReady,
        version: "1.3",
        size_hint_mb: 42,
        url: "https://github.com/LibreSprite/LibreSprite/releases/download/v1.3/libresprite-v1.3-windows-x86_64.zip",
        sha256: "8408d2f962121948e9fbee053756b5e1e7e88d6d645120574d13fca66d475874",
        cache_filename: "libresprite-v1.3-windows-x86_64.zip",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Zip,
        entry: "LibreSprite.exe",
        default_args: "",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official LibreSprite v1.3 pixel art & sprite animation editor Win64 ZIP (SHA-256 verified).",
        local_hint: "libresprite-v1.3-windows-x86_64.zip",
    },
    // 9. Spine 2D
    Recipe {
        id: "up-spine",
        title: "Spine 2D",
        publisher: "Esoteric Software",
        license: "Esoteric Software License",
        category: Category::Dev3d,
        tier: CompatTier::Experimental,
        version: "4.2",
        size_hint_mb: 45,
        url: "https://esotericsoftware.com/spine-download",
        sha256: "",
        cache_filename: "SpineSetup.exe",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::LocalOrPortal,
        entry: "SpineSetup.exe",
        default_args: "",
        runner: RunnerKind::Peldr,
        deps: &["up-runtime-mesa"],
        notes: "Download official trial/licensed SpineSetup.exe from esotericsoftware.com into /home/Downloads, then Install Local (requires up-runtime-mesa). Free native MIT alternative: bonestudio.",
        local_hint: "SpineSetup.exe",
    },
    // 10. Tailscale Mesh VPN
    Recipe {
        id: "up-tailscale",
        title: "Tailscale Mesh VPN",
        publisher: "Tailscale Inc.",
        license: "BSD-3-Clause",
        category: Category::Browsers,
        tier: CompatTier::RuntimeReady,
        version: "1.106.6",
        size_hint_mb: 164,
        url: "https://pkgs.tailscale.com/stable/tailscale-setup-1.106.6-amd64.msi",
        sha256: "",
        cache_filename: "tailscale-setup-1.106.6-amd64.msi",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Msi,
        entry: "tailscaled.exe",
        default_args: "--tun=userspace-networking --socks5-server=127.0.0.1:1055 --outbound-http-proxy-listen=127.0.0.1:1055",
        runner: RunnerKind::MsiExec,
        deps: &[],
        notes: "Official Tailscale Win64 MSI. Configured for userspace networking + SOCKS5/HTTP proxy on 127.0.0.1:1055.",
        local_hint: "tailscale-setup-1.106.6-amd64.msi",
    },
    // 11. Claude Code CLI
    Recipe {
        id: "up-claude-code",
        title: "Claude Code CLI",
        publisher: "Anthropic PBC",
        license: "Anthropic Commercial Terms",
        category: Category::LlmAi,
        tier: CompatTier::RuntimeReady,
        version: "2.1.358",
        size_hint_mb: 161,
        url: "https://registry.npmjs.org/@anthropic-ai/claude-code-win32-x64/-/claude-code-win32-x64-2.1.358.tgz",
        sha256: "d1c090f2df26b29a0c4995e74ebaf5b69296809abbe0eafcc6fd5e0e2cdbba22",
        cache_filename: "claude-code-win32-x64-2.1.358.tgz",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::TarGz,
        entry: "package/claude.exe",
        default_args: "--version",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Anthropic @anthropic-ai/claude-code-win32-x64 native Win64 binary tarball (SHA-256 verified). Runs standalone via peldr.",
        local_hint: "claude-code-win32-x64-2.1.358.tgz",
    },
    // 12. OpenAI Codex CLI
    Recipe {
        id: "up-codex-cli",
        title: "OpenAI Codex CLI",
        publisher: "OpenAI",
        license: "Apache-2.0",
        category: Category::LlmAi,
        tier: CompatTier::Verified,
        version: "0.180.0",
        size_hint_mb: 198,
        url: "https://github.com/openai/codex/releases/download/rust-v0.180.0/codex-x86_64-pc-windows-msvc.exe.zip",
        sha256: "d2255d6a79415c27b146af88255f6ea66844340f9d225bc1dda47be851fcf271",
        cache_filename: "codex-x86_64-pc-windows-msvc.exe.zip",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Zip,
        entry: "codex-x86_64-pc-windows-msvc.exe",
        default_args: "--version",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official OpenAI Codex standalone Rust Win64 binary ZIP (SHA-256 verified). Runs natively via peldr.",
        local_hint: "codex-x86_64-pc-windows-msvc.exe.zip",
    },
    // 13. Gemini CLI
    Recipe {
        id: "up-gemini-cli",
        title: "Gemini CLI",
        publisher: "Google LLC",
        license: "Apache-2.0",
        category: Category::LlmAi,
        tier: CompatTier::RuntimeReady,
        version: "0.74.1",
        size_hint_mb: 24,
        url: "https://registry.npmjs.org/@google/gemini-cli/-/gemini-cli-0.74.1.tgz",
        sha256: "12d15ca4ec5e94022ef7a82ea18328beb3c785d3cdb5fc1c42504f84bf2ae412",
        cache_filename: "gemini-cli-0.74.1.tgz",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::TarGz,
        entry: "package/bundle/gemini.js",
        default_args: "--version",
        runner: RunnerKind::Node,
        deps: &["up-runtime-node"],
        notes: "Official npm tarball for @google/gemini-cli (SHA-256 verified). Executes package/bundle/gemini.js via up-runtime-node.",
        local_hint: "gemini-cli-0.74.1.tgz",
    },
    // 14. OpenCode CLI
    Recipe {
        id: "up-opencode",
        title: "OpenCode CLI",
        publisher: "Anomaly / OpenCode",
        license: "MIT",
        category: Category::LlmAi,
        tier: CompatTier::RuntimeReady,
        version: "2.6.7",
        size_hint_mb: 125,
        url: "https://github.com/anomalyco/opencode/releases/download/v2.6.7/opencode-windows-x64.zip",
        sha256: "f0714eb89b2dc8390b75f1a739f7ac6bd1a873b046db6673672dd9d8d939f1c2",
        cache_filename: "opencode-windows-x64.zip",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Zip,
        entry: "opencode.exe",
        default_args: "",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official OpenCode terminal AI coding agent Win64 ZIP (MIT, SHA-256 verified).",
        local_hint: "opencode-windows-x64.zip",
    },
    // 15. Aider AI Pair Programmer
    Recipe {
        id: "up-aider",
        title: "Aider AI Pair Programmer",
        publisher: "Paul Gauthier / Aider",
        license: "Apache-2.0",
        category: Category::LlmAi,
        tier: CompatTier::RuntimeReady,
        version: "0.86.2",
        size_hint_mb: 2,
        url: "https://files.pythonhosted.org/packages/39/45/71111a018c653b7e743216188fb73cd640a86abbda56b7e430f65cd45d23/aider_chat-0.86.2.tar.gz",
        sha256: "f38a9d322f5609f0c13af82d50c6a11170185b3fdf26956e4a7e89ba19819159",
        cache_filename: "aider_chat-0.86.2.tar.gz",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::TarGz,
        entry: "aider_chat-0.86.2/aider/__main__.py",
        default_args: "--version",
        runner: RunnerKind::Python,
        deps: &["up-runtime-python"],
        notes: "Official PyPI source tarball for aider-chat 0.86.2 (SHA-256 verified). Runs via up-runtime-python.",
        local_hint: "aider_chat-0.86.2.tar.gz",
    },
    // 16. Goose AI CLI
    Recipe {
        id: "up-goose",
        title: "Goose AI CLI",
        publisher: "Block / AAIF Goose",
        license: "Apache-2.0",
        category: Category::LlmAi,
        tier: CompatTier::RuntimeReady,
        version: "1.64.0",
        size_hint_mb: 52,
        url: "https://github.com/aaif-goose/goose/releases/download/v1.64.0/goose-x86_64-pc-windows-msvc.zip",
        sha256: "a02da1200886369806c601bc0772acfdd8da6814d20b936a6ff3928b6537ba60",
        cache_filename: "goose-x86_64-pc-windows-msvc.zip",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Zip,
        entry: "goose.exe",
        default_args: "--version",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Goose open-source autonomous developer agent Win64 ZIP (Apache-2.0, SHA-256 verified).",
        local_hint: "goose-x86_64-pc-windows-msvc.zip",
    },
    // 17. Ollama Local LLM
    Recipe {
        id: "up-ollama",
        title: "Ollama Local LLM",
        publisher: "Ollama Inc.",
        license: "MIT",
        category: Category::LlmAi,
        tier: CompatTier::RuntimeReady,
        version: "0.40.26",
        size_hint_mb: 1728,
        url: "https://github.com/ollama/ollama/releases/download/v0.40.26/ollama-windows-amd64.zip",
        sha256: "29af00634c3e9122d0c48bc4973b96b5a1fd62ce359b0a25043c36c522bfc891",
        cache_filename: "ollama-windows-amd64.zip",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Zip,
        entry: "ollama.exe",
        default_args: "serve",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Ollama Win64 portable ZIP (MIT, SHA-256 verified). Streaming download & extraction in constant RAM.",
        local_hint: "ollama-windows-amd64.zip",
    },
    // 18. Claude Desktop
    Recipe {
        id: "up-claude-desktop",
        title: "Claude Desktop",
        publisher: "Anthropic PBC",
        license: "Anthropic Terms",
        category: Category::LlmAi,
        tier: CompatTier::Verified,
        version: "latest",
        size_hint_mb: 110,
        url: "https://storage.googleapis.com/osprey-downloads-c02f6a0d-347c-492b-a752-3e0651722e97/nest-win-x64/Claude-Setup-x64.exe",
        sha256: "",
        cache_filename: "Claude-Setup-x64.exe",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Exe,
        entry: "claude.exe",
        default_args: "--no-stdio-init",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Anthropic Claude Desktop Win64 setup EXE. Launches via peldr with --no-stdio-init.",
        local_hint: "Claude-Setup-x64.exe",
    },
    // 19. Cherry Studio
    Recipe {
        id: "up-cherrystudio",
        title: "Cherry Studio",
        publisher: "CherryHQ",
        license: "AGPL-3.0",
        category: Category::LlmAi,
        tier: CompatTier::Experimental,
        version: "2.2.11",
        size_hint_mb: 308,
        url: "https://github.com/CherryHQ/cherry-studio/releases/download/v2.2.11/Cherry-Studio-2.2.11-win-x64-portable.exe",
        sha256: "bddbc53ac9d20f21c3988b074f2bf444c37195654e09b94d3f50f7430acfec9c",
        cache_filename: "Cherry-Studio-2.2.11-win-x64-portable.exe",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Exe,
        entry: "Cherry-Studio-2.2.11-win-x64-portable.exe",
        default_args: "--disable-gpu",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Cherry Studio multi-provider AI desktop portable EXE (AGPL-3.0, SHA-256 verified).",
        local_hint: "Cherry-Studio-2.2.11-win-x64-portable.exe",
    },
    // 20. Jan AI Desktop
    Recipe {
        id: "up-jan",
        title: "Jan AI Desktop",
        publisher: "Menlo Research / Jan",
        license: "AGPL-3.0",
        category: Category::LlmAi,
        tier: CompatTier::Experimental,
        version: "0.8.8",
        size_hint_mb: 545,
        url: "https://github.com/janhq/jan/releases/download/v0.8.8/Jan_0.8.8_x64-setup.exe",
        sha256: "08aca371733b76200e44e95d677cdd15e96609f86f919de57b97a5358ca21e9b",
        cache_filename: "Jan_0.8.8_x64-setup.exe",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Exe,
        entry: "Jan.exe",
        default_args: "--disable-gpu",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Jan offline-first AI desktop setup EXE (AGPL-3.0, SHA-256 verified).",
        local_hint: "Jan_0.8.8_x64-setup.exe",
    },
    // 21. Node.js LTS Win64 Runtime
    Recipe {
        id: "up-runtime-node",
        title: "Node.js LTS Win64 Runtime",
        publisher: "OpenJS Foundation",
        license: "MIT",
        category: Category::Runtimes,
        tier: CompatTier::RuntimeReady,
        version: "22.14.0",
        size_hint_mb: 33,
        url: "https://nodejs.org/dist/v22.14.0/node-v22.14.0-win-x64.zip",
        sha256: "55b639295920b219bb2acbcfa00f90393a2789095b7323f79475c9f34795f217",
        cache_filename: "node-v22.14.0-win-x64.zip",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Zip,
        entry: "node-v22.14.0-win-x64/node.exe",
        default_args: "--version",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Node.js v22.14.0 LTS Win64 portable runtime (SHA-256 verified). Powers Claude Code & Gemini CLI.",
        local_hint: "node-v22.14.0-win-x64.zip",
    },
    // 22. Python 3.12 + uv Win64 Runtime
    Recipe {
        id: "up-runtime-python",
        title: "Python 3.12 + uv Win64 Runtime",
        publisher: "Python Software Foundation / Astral",
        license: "PSF / MIT",
        category: Category::Runtimes,
        tier: CompatTier::RuntimeReady,
        version: "3.12.9",
        size_hint_mb: 26,
        url: "https://www.python.org/ftp/python/3.12.9/python-3.12.9-embed-amd64.zip",
        sha256: "615861fb801e8b04c847598db4e1e46e4b046295017caa37cb5486dde72b5865",
        cache_filename: "python-3.12.9-embed-amd64.zip",
        secondary_url: "https://github.com/astral-sh/uv/releases/download/0.14.0/uv-x86_64-pc-windows-msvc.zip",
        secondary_sha256: "4599e5fcab7f4eb1c1524c2ead0a95f825971b5d32015cdc22477193b4b7e27f",
        secondary_filename: "uv-x86_64-pc-windows-msvc.zip",
        pkg_kind: PackageKind::Zip,
        entry: "python.exe",
        default_args: "--version",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Python 3.12.9 embeddable Win64 ZIP + Astral uv 0.14.0 ZIP (both SHA-256 verified). Powers Aider & Python CLIs.",
        local_hint: "python-3.12.9-embed-amd64.zip",
    },
    // 23. Mesa3D Vulkan/OpenGL + DXVK
    Recipe {
        id: "up-runtime-mesa",
        title: "Mesa3D Vulkan/OpenGL + DXVK",
        publisher: "DXVK / Mesa3D Project",
        license: "MIT / Zlib",
        category: Category::Runtimes,
        tier: CompatTier::Verified,
        version: "3.2.1",
        size_hint_mb: 18,
        url: "https://github.com/doitsujin/dxvk/releases/download/v3.2.1/dxvk-3.2.1.tar.gz",
        sha256: "18798917339c189a6b310f7f72a52fb85bbffc3b2c947b7934b5d271e522405c",
        cache_filename: "dxvk-3.2.1.tar.gz",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::TarGz,
        entry: "dxvk-3.2.1/x64/dxgi.dll",
        default_args: "",
        runner: RunnerKind::RuntimeLib,
        deps: &[],
        notes: "Official DXVK v3.2.1 Win64 D3D9/10/11/DXGI-over-Vulkan runtime DLLs (SHA-256 verified). Supports Blender & 3D apps.",
        local_hint: "dxvk-3.2.1.tar.gz",
    },
    // 24. Aside AI Browser
    Recipe {
        id: "up-aside",
        title: "Aside AI Browser",
        publisher: "AT YOUR SIDE INC",
        license: "Aside Software License",
        category: Category::Browsers,
        tier: CompatTier::Verified,
        version: "2.0.2650.118",
        size_hint_mb: 232,
        url: "https://releases.aside.com/dev-updater/windows/2.0.2650.118/Aside-2.0.2650.118-win-x64.crx3",
        sha256: "0d4a108bec54b821ca9f597a1cd9cf1d780725dcd7f08bd8c19bfc0b43e89bbb",
        cache_filename: "Aside-2.0.2650.118-win-x64.crx3",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Crx3,
        entry: "Aside.exe",
        default_args: "--disable-gpu --disable-direct-composition --disable-gpu-compositing --disable-quic --disable-http2 --ipc-connection-timeout=60 --no-default-browser-check --disable-stack-profiler --start-maximized",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Aside 2.0.2650.118 Win64 CRX3 (triple SHA-256 verified). Pre-starts aside-daemon.exe (:21420) and runs Aside.exe (Chromium 159 + WinUI 3) under full sandbox (>=4 GiB RAM or >=4 GiB disk pagefile recommended).",
        local_hint: "Aside-2.0.2650.118-win-x64.crx3",
    },
    // 25. Ego Lite AI Browser
    Recipe {
        id: "up-egolite",
        title: "Ego Lite AI Browser",
        publisher: "Citro Labs Pte. Limited",
        license: "Ego Lite Terms / MIT (ego-browser)",
        category: Category::Browsers,
        tier: CompatTier::Verified,
        version: "0.6.6.28",
        size_hint_mb: 364,
        url: "https://update.citrolabs.ai/service/update2",
        sha256: "",
        cache_filename: "ego-0.6.6.28-x64.crx3",
        secondary_url: "",
        secondary_sha256: "",
        secondary_filename: "",
        pkg_kind: PackageKind::Omaha4Crx3,
        entry: "ego.exe",
        default_args: "--disable-gpu --disable-direct-composition --disable-gpu-compositing --disable-quic --disable-http2 --ipc-connection-timeout=60 --no-first-run --no-default-browser-check --disable-stack-profiler --start-maximized",
        runner: RunnerKind::Peldr,
        deps: &[],
        notes: "Official Citro Labs Omaha4 CRX3 direct install to sandbox-whitelisted /home/AppData/Local/Programs/EgoLite/Application (ego.exe Chromium 160 GUI/V8 + ego-browser.exe + MCP verified with full sandbox).",
        local_hint: "ego-0.6.6.28-x64.crx3",
    },
];

pub fn find_recipe_index(id: &str) -> Option<usize> {
    RECIPES.iter().position(|r| r.id == id)
}

pub fn find_recipe(id: &str) -> Option<&'static Recipe> {
    find_recipe_index(id).map(|i| &RECIPES[i])
}

pub fn category_count(cat: Category) -> usize {
    RECIPES.iter().filter(|r| cat.matches(r.category)).count()
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

pub fn recipe_to_json(r: &Recipe) -> String {
    let mut deps_json = String::from("[");
    for (i, d) in r.deps.iter().enumerate() {
        if i > 0 {
            deps_json.push_str(", ");
        }
        deps_json.push('"');
        deps_json.push_str(&json_escape(d));
        deps_json.push('"');
    }
    deps_json.push(']');

    format!(
        "{{\n  \"id\": \"{}\",\n  \"title\": \"{}\",\n  \"publisher\": \"{}\",\n  \"license\": \"{}\",\n  \"category\": \"{}\",\n  \"compat_tier\": \"{}\",\n  \"version\": \"{}\",\n  \"size_hint_mb\": {},\n  \"url\": \"{}\",\n  \"sha256\": \"{}\",\n  \"secondary_url\": \"{}\",\n  \"secondary_sha256\": \"{}\",\n  \"package_kind\": \"{}\",\n  \"entry\": \"{}\",\n  \"default_args\": \"{}\",\n  \"runner\": \"{}\",\n  \"deps\": {},\n  \"notes\": \"{}\",\n  \"policy\": \"direct-official-vendor-download-no-rehosting\"\n}}",
        json_escape(r.id),
        json_escape(r.title),
        json_escape(r.publisher),
        json_escape(r.license),
        r.category.key(),
        r.tier.json_key(),
        json_escape(r.version),
        r.size_hint_mb,
        json_escape(r.url),
        json_escape(r.sha256),
        json_escape(r.secondary_url),
        json_escape(r.secondary_sha256),
        r.pkg_kind.json_key(),
        json_escape(r.entry),
        json_escape(r.default_args),
        r.runner.json_key(),
        deps_json,
        json_escape(r.notes),
    )
}

pub fn catalog_to_json() -> String {
    let mut items: Vec<String> = Vec::with_capacity(RECIPE_COUNT);
    for r in &RECIPES {
        items.push(recipe_to_json(r));
    }
    format!(
        "{{\n  \"schema\": \"freemodos.upget.catalog.v1\",\n  \"installer\": \"upget\",\n  \"version\": \"0.3.1\",\n  \"policy\": \"Zero third-party binary hosting; direct official HTTPS downloads with explicit user consent\",\n  \"recipe_count\": {},\n  \"recipes\": [\n{}\n  ]\n}}\n",
        RECIPE_COUNT,
        items.join(",\n")
    )
}
