//! Data models, preloaded catalog/snippets, hand-written lossless JSON config persistence,
//! atomic file save helper, and Markdown workflow export (`no_std + alloc`, zero-float).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use studio_io::FsBackend;

pub const CONFIG_PATH: &str = "/home/.appdata/quickbar/config.json";
pub const CONFIG_TMP_PATH: &str = "/home/.appdata/quickbar/config.json.tmp";
pub const EXPORT_JSON_PATH: &str = "/home/quickbar_config.json";
pub const EXPORT_MD_PATH: &str = "/home/quickbar_workflows.md";

/// 5 instant QuickBar command palette scopes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    Apps,
    Files,
    Snippets,
    Tools,
}

impl Scope {
    pub const ALL_SCOPES: [Scope; 5] = [
        Scope::All,
        Scope::Apps,
        Scope::Files,
        Scope::Snippets,
        Scope::Tools,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Scope::All => "All",
            Scope::Apps => "Apps",
            Scope::Files => "Files",
            Scope::Snippets => "Snippets",
            Scope::Tools => "Tools",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Scope::All => "all",
            Scope::Apps => "apps",
            Scope::Files => "files",
            Scope::Snippets => "snippets",
            Scope::Tools => "tools",
        }
    }

    pub fn from_slug(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "apps" => Scope::Apps,
            "files" => Scope::Files,
            "snippets" => Scope::Snippets,
            "tools" => Scope::Tools,
            _ => Scope::All,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Scope::All => Scope::Apps,
            Scope::Apps => Scope::Files,
            Scope::Files => Scope::Snippets,
            Scope::Snippets => Scope::Tools,
            Scope::Tools => Scope::All,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    DarkObsidian,
    LightFrost,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            ThemeMode::DarkObsidian => ThemeMode::LightFrost,
            ThemeMode::LightFrost => ThemeMode::DarkObsidian,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            ThemeMode::DarkObsidian => "dark",
            ThemeMode::LightFrost => "light",
        }
    }

    pub fn from_slug(s: &str) -> Self {
        if s.trim().eq_ignore_ascii_case("light") {
            ThemeMode::LightFrost
        } else {
            ThemeMode::DarkObsidian
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppSource {
    Installed,
    SystemBin,
    Builtin,
}

impl AppSource {
    pub fn badge(self) -> &'static str {
        match self {
            AppSource::Installed => "PKG",
            AppSource::SystemBin => "BIN",
            AppSource::Builtin => "SYS",
        }
    }
}

/// Discovered or curated launchable FreeModOS application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub summary: String,
    pub exec_path: String,
    pub args: String,
    pub cwd: String,
    pub category: String,
    pub keywords: String,
    pub source: AppSource,
}

/// Discovered file or directory under `/home`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub ext: String,
}

/// Reusable text snippet or command workflow persisted in `config.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    pub id: u32,
    pub title: String,
    pub alias: String,
    pub category: String,
    pub content: String,
    pub is_workflow: bool,
    pub pinned: bool,
}

/// Quick built-in tool / example command in the Tools scope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolEntry {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub alias: &'static str,
    pub keywords: &'static str,
    pub action: ToolAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolAction {
    FillQuery(&'static str),
    RescanOs,
    SaveConfig,
    LoadConfig,
    ExportJson,
    ExportMarkdown,
    ToggleTheme,
}

/// Persisted configuration stored atomically in `/home/.appdata/quickbar/config.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickBarConfig {
    pub theme: ThemeMode,
    pub default_scope: Scope,
    pub recent_queries: Vec<String>,
    pub snippets: Vec<Snippet>,
}

impl QuickBarConfig {
    pub fn default_config() -> Self {
        Self {
            theme: ThemeMode::DarkObsidian,
            default_scope: Scope::All,
            recent_queries: vec![
                String::from("(128 + 256) * 4"),
                String::from("100 km to mi"),
                String::from("#38BDF8"),
                String::from("256 mib to mb"),
            ],
            snippets: preloaded_snippets(),
        }
    }

    pub fn next_snippet_id(&self) -> u32 {
        self.snippets
            .iter()
            .map(|s| s.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }
}

/// 8 curated developer & productivity snippets and command workflows.
pub fn preloaded_snippets() -> Vec<Snippet> {
    vec![
        Snippet {
            id: 1,
            title: String::from("Sync Package Index"),
            alias: String::from("pkgsync"),
            category: String::from("System"),
            content: String::from("pkg sync && pkg list"),
            is_workflow: true,
            pinned: true,
        },
        Snippet {
            id: 2,
            title: String::from("Inspect Semantic UI Tree"),
            alias: String::from("uitree"),
            category: String::from("DevTools"),
            content: String::from("fmos-bus ui-tree --active"),
            is_workflow: true,
            pinned: true,
        },
        Snippet {
            id: 3,
            title: String::from("ISO-8601 UTC Timestamp"),
            alias: String::from("isodate"),
            category: String::from("Productivity"),
            content: String::from("2026-12-25T09:30:00Z"),
            is_workflow: false,
            pinned: true,
        },
        Snippet {
            id: 4,
            title: String::from("UUID v4 Request Template"),
            alias: String::from("uuid"),
            category: String::from("DevTools"),
            content: String::from("fmos-7b2e9c41-4a8d-4e3f-9b12-8c04e1a9d6f3"),
            is_workflow: false,
            pinned: false,
        },
        Snippet {
            id: 5,
            title: String::from("SHA-256 Artifact Checksum"),
            alias: String::from("sha256"),
            category: String::from("Security"),
            content: String::from("sha256sum /home/quickbar_config.json"),
            is_workflow: true,
            pinned: false,
        },
        Snippet {
            id: 6,
            title: String::from("Semantic Act SetValue Command"),
            alias: String::from("uiact"),
            category: String::from("DevTools"),
            content: String::from("fmos-bus ui-act --node 20 --action set_value --arg \"100 km to mi\""),
            is_workflow: true,
            pinned: false,
        },
        Snippet {
            id: 7,
            title: String::from("FreeModOS Bare-Metal Release Build"),
            alias: String::from("rustrel"),
            category: String::from("Build"),
            content: String::from("cargo build --release --target x86_64-unknown-none"),
            is_workflow: true,
            pinned: false,
        },
        Snippet {
            id: 8,
            title: String::from("Daily Standup Note Template"),
            alias: String::from("standup"),
            category: String::from("Notes"),
            content: String::from("## Standup (2026-12-25)\n- Done: QuickBar launcher verified\n- Next: Ship v0.6.0 productivity suite\n- Blockers: None"),
            is_workflow: false,
            pinned: false,
        },
    ]
}

/// Curated core FreeModOS application launcher catalog.
pub fn builtin_apps() -> Vec<AppEntry> {
    vec![
        AppEntry {
            id: String::from("store"),
            name: String::from("FreeModOS App Store"),
            summary: String::from("Browse, install, and update native FreeModOS apps"),
            exec_path: String::from("/bin/store.elf"),
            args: String::new(),
            cwd: String::from("/home"),
            category: String::from("System"),
            keywords: String::from("appstore pkg install packages software"),
            source: AppSource::Builtin,
        },
        AppEntry {
            id: String::from("term"),
            name: String::from("FreeModOS Terminal"),
            summary: String::from("Interactive shell, command workflows, and CLI tools"),
            exec_path: String::from("/bin/term.elf"),
            args: String::new(),
            cwd: String::from("/home"),
            category: String::from("System"),
            keywords: String::from("shell console cli bash sh cmd terminal"),
            source: AppSource::Builtin,
        },
        AppEntry {
            id: String::from("explorer"),
            name: String::from("FreeModOS Files"),
            summary: String::from("Browse /home directories, documents, and installed apps"),
            exec_path: String::from("/bin/explorer.elf"),
            args: String::from("/home"),
            cwd: String::from("/home"),
            category: String::from("System"),
            keywords: String::from("explorer file manager folders documents"),
            source: AppSource::Builtin,
        },
        AppEntry {
            id: String::from("settings"),
            name: String::from("System Settings"),
            summary: String::from("Display, theme, language, network, and app permissions"),
            exec_path: String::from("/bin/settings.elf"),
            args: String::new(),
            cwd: String::from("/home"),
            category: String::from("System"),
            keywords: String::from("preferences config display network theme"),
            source: AppSource::Builtin,
        },
        AppEntry {
            id: String::from("hbrowser"),
            name: String::from("FreeModOS Web Browser"),
            summary: String::from("Native web browser and local HTML documentation viewer"),
            exec_path: String::from("/bin/hbrowser.elf"),
            args: String::new(),
            cwd: String::from("/home"),
            category: String::from("Internet"),
            keywords: String::from("browser web http html internet hbrowser"),
            source: AppSource::Builtin,
        },
        AppEntry {
            id: String::from("notepad"),
            name: String::from("Notepad"),
            summary: String::from("Fast plain-text and code editor for /home files"),
            exec_path: String::from("/bin/notepad.elf"),
            args: String::new(),
            cwd: String::from("/home"),
            category: String::from("Productivity"),
            keywords: String::from("editor text notes write"),
            source: AppSource::Builtin,
        },
        AppEntry {
            id: String::from("taskmgr"),
            name: String::from("Task Manager"),
            summary: String::from("Inspect running processes, CPU, and memory usage"),
            exec_path: String::from("/bin/taskmgr.elf"),
            args: String::new(),
            cwd: String::from("/home"),
            category: String::from("System"),
            keywords: String::from("process monitor cpu memory activity"),
            source: AppSource::Builtin,
        },
        AppEntry {
            id: String::from("calc"),
            name: String::from("System Calculator"),
            summary: String::from("Standalone desktop calculator"),
            exec_path: String::from("/bin/calc.elf"),
            args: String::new(),
            cwd: String::from("/home"),
            category: String::from("Utilities"),
            keywords: String::from("math calculator arithmetic"),
            source: AppSource::Builtin,
        },
    ]
}

/// Built-in quick tools & live command recipes for the Tools scope.
pub fn builtin_tools() -> Vec<ToolEntry> {
    vec![
        ToolEntry {
            id: "tool_calc_expr",
            title: "Calculator: (128 + 256) * 4",
            subtitle: "Fixed-point expression with Dec / Hex / Bin readouts",
            alias: "calc",
            keywords: "math expression arithmetic hex bin",
            action: ToolAction::FillQuery("(128 + 256) * 4"),
        },
        ToolEntry {
            id: "tool_calc_pow",
            title: "Calculator: 2^16 Power & Hex",
            subtitle: "Exact integer exponentiation -> 65,536 (0x10000)",
            alias: "pow",
            keywords: "power exponent bits 65536 hex",
            action: ToolAction::FillQuery("2^16"),
        },
        ToolEntry {
            id: "tool_unit_len",
            title: "Unit Converter: 100 km to mi",
            subtitle: "Exact fixed-point Length conversion (km -> miles)",
            alias: "km2mi",
            keywords: "length distance km miles unit convert",
            action: ToolAction::FillQuery("100 km to mi"),
        },
        ToolEntry {
            id: "tool_unit_temp",
            title: "Unit Converter: 72 f to c",
            subtitle: "Temperature conversion (Fahrenheit -> Celsius)",
            alias: "f2c",
            keywords: "temperature fahrenheit celsius weather convert",
            action: ToolAction::FillQuery("72 f to c"),
        },
        ToolEntry {
            id: "tool_unit_data",
            title: "Storage Converter: 256 mib to mb",
            subtitle: "IEC binary MiB to SI decimal MB storage conversion",
            alias: "mib2mb",
            keywords: "storage bytes mib mb gib gb memory",
            action: ToolAction::FillQuery("256 mib to mb"),
        },
        ToolEntry {
            id: "tool_unit_mass",
            title: "Mass Converter: 12 kg to lb",
            subtitle: "Exact international avoirdupois kg -> lb conversion",
            alias: "kg2lb",
            keywords: "weight mass kg lb pounds",
            action: ToolAction::FillQuery("12 kg to lb"),
        },
        ToolEntry {
            id: "tool_color_hex",
            title: "Color Swatch Inspector: #38BDF8",
            subtitle: "Live swatch with RGB, HSL, CMYK & WCAG contrast hint",
            alias: "color",
            keywords: "hex rgb hsl swatch palette css",
            action: ToolAction::FillQuery("#38BDF8"),
        },
        ToolEntry {
            id: "tool_radix_hex",
            title: "Radix Inspector: 0xFF",
            subtitle: "Convert hex/bin/oct/dec integers instantaneously",
            alias: "hex",
            keywords: "radix base hex binary octal ascii",
            action: ToolAction::FillQuery("0xFF"),
        },
        ToolEntry {
            id: "tool_rescan",
            title: "Rescan OS Apps & /home Files",
            subtitle: "Refresh /home/apps/*/manifest.txt, /bin/*.elf, and /home",
            alias: "rescan",
            keywords: "refresh discover reload index apps files",
            action: ToolAction::RescanOs,
        },
        ToolEntry {
            id: "tool_export_json",
            title: "Export Config to /home/quickbar_config.json",
            subtitle: "Write full JSON backup of snippets, workflows & settings",
            alias: "exportjson",
            keywords: "export backup json config",
            action: ToolAction::ExportJson,
        },
        ToolEntry {
            id: "tool_export_md",
            title: "Export Workflows to /home/quickbar_workflows.md",
            subtitle: "Generate clean Markdown cheat-sheet of all workflows",
            alias: "exportmd",
            keywords: "export markdown docs workflows cheat sheet",
            action: ToolAction::ExportMarkdown,
        },
        ToolEntry {
            id: "tool_save",
            title: "Save Config Atomically (.appdata)",
            subtitle: "Persist to /home/.appdata/quickbar/config.json",
            alias: "save",
            keywords: "persist save atomic config",
            action: ToolAction::SaveConfig,
        },
        ToolEntry {
            id: "tool_load",
            title: "Reload Saved Config (.appdata)",
            subtitle: "Restore snippets & settings from /home/.appdata/quickbar/config.json",
            alias: "reload",
            keywords: "load restore reload config",
            action: ToolAction::LoadConfig,
        },
        ToolEntry {
            id: "tool_theme",
            title: "Toggle Obsidian Dark / Frost Light Theme",
            subtitle: "Switch QuickBar palette appearance instantly",
            alias: "theme",
            keywords: "dark light appearance color mode",
            action: ToolAction::ToggleTheme,
        },
    ]
}

/// Atomic file writer: writes to `.tmp` then atomically renames on FreeModOS (`NativeFs`),
/// and writes cleanly via `FsBackend` on host (`MemoryFs`).
pub fn write_file_atomic<F: FsBackend>(
    fs: &mut F,
    path: &str,
    tmp_path: &str,
    data: &[u8],
) -> Result<(), String> {
    #[cfg(target_os = "none")]
    {
        fs.write_file(tmp_path, data)?;
        if userlib::syscall::rename(tmp_path.as_bytes(), path.as_bytes()).is_ok() {
            return Ok(());
        }
        // Fallback if filesystem mount does not support cross-entry rename
        let _ = userlib::syscall::unlink(tmp_path.as_bytes());
        fs.write_file(path, data)
    }
    #[cfg(not(target_os = "none"))]
    {
        let _ = tmp_path;
        fs.write_file(path, data)
    }
}

// ===========================================================================
// Manifest Parser (`/home/apps/<id>/manifest.txt`)
// ===========================================================================

/// Parse a FreeModOS package `manifest.txt` into an `AppEntry`.
pub fn parse_app_manifest(dir_name: &str, text: &str) -> Option<AppEntry> {
    let mut id = String::from(dir_name);
    let mut name = String::new();
    let mut summary = String::new();
    let mut entry = String::new();
    let mut kind = String::from("app");

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // Support both `key value` (standard FreeModOS fmpkg manifest) and `key=value` / `key: value`
        let (k, v) = if let Some((a, b)) = line.split_once('=') {
            (a.trim(), b.trim())
        } else if let Some((a, b)) = line.split_once(':') {
            (a.trim(), b.trim())
        } else if let Some((a, b)) = line.split_once(char::is_whitespace) {
            (a.trim(), b.trim())
        } else {
            continue;
        };
        match k.to_ascii_lowercase().as_str() {
            "id" if !v.is_empty() => id = String::from(v),
            "name" if !v.is_empty() => name = String::from(v),
            "summary" if !v.is_empty() => summary = String::from(v),
            "entry" if !v.is_empty() => entry = String::from(v),
            "kind" if !v.is_empty() => kind = String::from(v),
            _ => {}
        }
    }

    if kind.eq_ignore_ascii_case("library") || kind.eq_ignore_ascii_case("data") {
        return None;
    }

    if name.is_empty() {
        name = capitalize_slug(&id);
    }
    if summary.is_empty() {
        summary = format!("Installed FreeModOS application ({id})");
    }
    let exec_path = if entry.is_empty() {
        format!("/home/apps/{dir_name}/bin/{id}.elf")
    } else if entry.starts_with('/') {
        entry
    } else {
        format!("/home/apps/{dir_name}/{}", entry.trim_start_matches("./"))
    };

    Some(AppEntry {
        keywords: format!("{id} {dir_name} installed app pkg"),
        cwd: format!("/home/.appdata/{id}"),
        id,
        name,
        summary,
        exec_path,
        args: String::new(),
        category: String::from("Installed"),
        source: AppSource::Installed,
    })
}

pub fn capitalize_slug(slug: &str) -> String {
    let mut out = String::new();
    let mut cap = true;
    for ch in slug.chars() {
        if ch == '-' || ch == '_' {
            out.push(' ');
            cap = true;
        } else if cap {
            for up in ch.to_uppercase() {
                out.push(up);
            }
            cap = false;
        } else {
            out.push(ch);
        }
    }
    out
}

// ===========================================================================
// Lossless JSON Serializer & Parser for `QuickBarConfig`
// ===========================================================================

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn serialize_config_json(cfg: &QuickBarConfig) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("{\n");
    out.push_str("  \"schema\": \"freemodos.quickbar.config.v1\",\n");
    out.push_str("  \"version\": \"0.1.0\",\n");
    out.push_str("  \"theme\": ");
    push_json_str(&mut out, cfg.theme.slug());
    out.push_str(",\n  \"default_scope\": ");
    push_json_str(&mut out, cfg.default_scope.slug());
    out.push_str(",\n  \"recent_queries\": [");
    for (i, q) in cfg.recent_queries.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        push_json_str(&mut out, q);
    }
    out.push_str("],\n  \"snippets\": [\n");
    for (i, s) in cfg.snippets.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", s.id));
        out.push_str("      \"title\": ");
        push_json_str(&mut out, &s.title);
        out.push_str(",\n      \"alias\": ");
        push_json_str(&mut out, &s.alias);
        out.push_str(",\n      \"category\": ");
        push_json_str(&mut out, &s.category);
        out.push_str(",\n      \"content\": ");
        push_json_str(&mut out, &s.content);
        out.push_str(&format!(
            ",\n      \"is_workflow\": {},\n      \"pinned\": {}\n    }}",
            if s.is_workflow { "true" } else { "false" },
            if s.pinned { "true" } else { "false" }
        ));
        if i + 1 < cfg.snippets.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n}\n");
    out
}

/// Minimal zero-dependency JSON AST for lossless config parsing.
#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool(bool),
    Num(i64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            JsonVal::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Arr(v) => Some(v.as_slice()),
            _ => None,
        }
    }
    fn get(&self, key: &str) -> Option<&JsonVal> {
        match self {
            JsonVal::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_val(&mut self) -> Option<JsonVal> {
        if self.depth > 24 {
            return None;
        }
        let b = self.peek()?;
        match b {
            b'"' => self.parse_string().map(JsonVal::Str),
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b't' => self.expect_lit(b"true").map(|_| JsonVal::Bool(true)),
            b'f' => self.expect_lit(b"false").map(|_| JsonVal::Bool(false)),
            b'n' => self.expect_lit(b"null").map(|_| JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_num().map(JsonVal::Num),
            _ => None,
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> Option<()> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Some(())
        } else {
            None
        }
    }

    fn parse_num(&mut self) -> Option<i64> {
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_digit()
                || matches!(self.bytes[self.pos], b'.' | b'e' | b'E' | b'+' | b'-'))
        {
            self.pos += 1;
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        let int_s = s.split('.').next().unwrap_or(s);
        int_s.parse::<i64>().ok()
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.bytes.get(self.pos) != Some(&b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'u' => {
                        let hex = core::str::from_utf8(self.bytes.get(self.pos..self.pos + 4)?).ok()?;
                        let code = u32::from_str_radix(hex, 16).ok()?;
                        self.pos += 4;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    _ => return None,
                }
            } else {
                // Decode full UTF-8 character safely
                let rest = core::str::from_utf8(&self.bytes[self.pos..]).ok()?;
                let ch = rest.chars().next()?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        None
    }

    fn parse_arr(&mut self) -> Option<JsonVal> {
        self.pos += 1; // '['
        self.depth += 1;
        let mut arr = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            self.depth -= 1;
            return Some(JsonVal::Arr(arr));
        }
        loop {
            arr.push(self.parse_val()?);
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                }
                b']' => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Some(JsonVal::Arr(arr));
                }
                _ => return None,
            }
        }
    }

    fn parse_obj(&mut self) -> Option<JsonVal> {
        self.pos += 1; // '{'
        self.depth += 1;
        let mut pairs = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            self.depth -= 1;
            return Some(JsonVal::Obj(pairs));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            let val = self.parse_val()?;
            pairs.push((key, val));
            match self.peek()? {
                b',' => {
                    self.pos += 1;
                }
                b'}' => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Some(JsonVal::Obj(pairs));
                }
                _ => return None,
            }
        }
    }
}

pub fn parse_config_json(text: &str) -> Result<QuickBarConfig, String> {
    let mut parser = JsonParser {
        bytes: text.as_bytes(),
        pos: 0,
        depth: 0,
    };
    let root = parser
        .parse_val()
        .ok_or_else(|| String::from("Invalid QuickBar config JSON syntax"))?;

    let theme = root
        .get("theme")
        .and_then(JsonVal::as_str)
        .map(ThemeMode::from_slug)
        .unwrap_or(ThemeMode::DarkObsidian);
    let default_scope = root
        .get("default_scope")
        .and_then(JsonVal::as_str)
        .map(Scope::from_slug)
        .unwrap_or(Scope::All);

    let mut recent_queries = Vec::new();
    if let Some(arr) = root.get("recent_queries").and_then(JsonVal::as_arr) {
        for item in arr.iter().take(12) {
            if let Some(s) = item.as_str() {
                if !s.trim().is_empty() {
                    recent_queries.push(String::from(s));
                }
            }
        }
    }

    let mut snippets = Vec::new();
    if let Some(arr) = root.get("snippets").and_then(JsonVal::as_arr) {
        for (idx, item) in arr.iter().enumerate() {
            let id = item
                .get("id")
                .and_then(JsonVal::as_i64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or((idx + 1) as u32);
            let title = item
                .get("title")
                .and_then(JsonVal::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let content = item
                .get("content")
                .and_then(JsonVal::as_str)
                .unwrap_or("")
                .to_string();
            if title.is_empty() || content.is_empty() {
                continue;
            }
            let alias = item
                .get("alias")
                .and_then(JsonVal::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let category = item
                .get("category")
                .and_then(JsonVal::as_str)
                .unwrap_or("General")
                .trim()
                .to_string();
            let is_workflow = item
                .get("is_workflow")
                .and_then(JsonVal::as_bool)
                .unwrap_or(false);
            let pinned = item
                .get("pinned")
                .and_then(JsonVal::as_bool)
                .unwrap_or(false);
            snippets.push(Snippet {
                id,
                title,
                alias,
                category,
                content,
                is_workflow,
                pinned,
            });
        }
    }

    if snippets.is_empty() {
        snippets = preloaded_snippets();
    }

    Ok(QuickBarConfig {
        theme,
        default_scope,
        recent_queries,
        snippets,
    })
}

// ===========================================================================
// Markdown Workflow & Snippet Library Exporter (`/home/quickbar_workflows.md`)
// ===========================================================================

pub fn export_workflows_markdown(cfg: &QuickBarConfig, app_count: usize, file_count: usize) -> String {
    let mut md = String::with_capacity(2048);
    md.push_str("# QuickBar Workflows & Snippets Library\n\n");
    md.push_str(&format!(
        "- **Schema**: `freemodos.quickbar.config.v1` (QuickBar `v0.1.0`)\n\
         - **Theme**: `{}` | **Default Scope**: `{}`\n\
         - **Indexed Catalog**: {} Apps · {} Home Files · {} Snippets & Workflows\n\n",
        cfg.theme.slug(),
        cfg.default_scope.label(),
        app_count,
        file_count,
        cfg.snippets.len()
    ));

    md.push_str("## Quick Summary Table\n\n");
    md.push_str("| Pinned | Type | Alias | Title | Category |\n");
    md.push_str("| :---: | :---: | :--- | :--- | :--- |\n");
    for s in &cfg.snippets {
        let pin = if s.pinned { "★" } else { "—" };
        let kind = if s.is_workflow { "Workflow" } else { "Snippet" };
        let alias = if s.alias.is_empty() { "—" } else { s.alias.as_str() };
        md.push_str(&format!(
            "| {pin} | {kind} | `{alias}` | {} | {} |\n",
            s.title.replace('|', "\\|"),
            s.category.replace('|', "\\|")
        ));
    }

    md.push_str("\n## Detailed Workflows & Snippets\n\n");
    for s in &cfg.snippets {
        let kind = if s.is_workflow { "Workflow" } else { "Snippet" };
        let pin_tag = if s.pinned { " [Pinned]" } else { "" };
        md.push_str(&format!("### {} ({}){}\n\n", s.title, kind, pin_tag));
        md.push_str(&format!(
            "- **Alias**: `{}` | **Category**: `{}`\n\n",
            if s.alias.is_empty() { "none" } else { &s.alias },
            s.category
        ));
        let fence = if s.is_workflow { "sh" } else { "text" };
        md.push_str(&format!("```{fence}\n{}\n```\n\n", s.content));
    }

    md.push_str("## Built-in Instant Commands Reference\n\n");
    md.push_str("- **Fixed-Point Calculator**: `(128 + 256) * 4`, `2^16`, `1024 / 8`, `19.99 * 12`, `sqrt(144)`\n");
    md.push_str("- **Unit Converter**: `100 km to mi`, `72 f to c`, `256 mib to mb`, `12 kg to lb`\n");
    md.push_str("- **Color & Radix Inspector**: `#38BDF8`, `rgb(56, 189, 248)`, `0xFF`, `255 to bin`\n");
    md
}
