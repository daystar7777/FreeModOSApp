//! Pure state engine, embedded default recipe slot reader, CLI parser, and manifest codec for UpGet.

#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

use crate::catalog::{
    find_recipe, find_recipe_index, json_escape, Category, Recipe, TierFilter, RECIPES,
    RECIPE_COUNT,
};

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

pub const UPSTREAM_ROOT: &str = "/home/apps-upstream";
pub const CACHE_DIR: &str = "/home/apps-upstream/.cache";
pub const DOWNLOADS_DIR: &str = "/home/Downloads";
pub const INSTALLED_MARKER: &str = ".upget-installed.json";
pub const ASIDE_APP_DIR: &str = "/home/AppData/Local/Aside/Application";
/// Kernel `restricted_path_allowed()` whitelists `/home/AppData/Local/Programs/` for sandboxed
/// Chromium child processes (eliminating `GPU process launch failed: error_code=39` with full
/// Chromium 160 sandbox enabled!).
pub const EGOLITE_APP_DIR: &str = "/home/AppData/Local/Programs/EgoLite/Application";
pub const LEGACY_EGOLITE_APP_DIR: &str = "/home/AppData/Local/Citro Labs/ego lite/Application";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Omaha4Target {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

/// Parses an official Chromium Omaha4 JSON update response (stripping XSSI `)]}'` prefix)
/// and extracts the `nextversion`, first HTTPS download `url`, and `out.sha256`.
pub fn parse_omaha4_response(raw: &str) -> Result<Omaha4Target, String> {
    let body = raw
        .strip_prefix(")]}'")
        .unwrap_or(raw)
        .trim();
    let version = extract_omaha_str(body, "\"nextversion\"")
        .unwrap_or_else(|| String::from("latest"));
    let url = extract_omaha_str(body, "\"url\"")
        .ok_or_else(|| String::from("Omaha4 response missing download url"))?;
    if !url.starts_with("https://") {
        return Err(String::from("Omaha4 download url is not HTTPS"));
    }
    let sha256 = extract_omaha_str(body, "\"sha256\"")
        .ok_or_else(|| String::from("Omaha4 response missing sha256"))?;
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(String::from("Omaha4 response returned invalid sha256"));
    }
    Ok(Omaha4Target {
        version,
        url,
        sha256,
    })
}

fn extract_omaha_str(haystack: &str, key: &str) -> Option<String> {
    let mut rest = haystack;
    while let Some(pos) = rest.find(key) {
        let after = rest[pos + key.len()..].trim_start();
        let Some(after_colon) = after.strip_prefix(':') else {
            rest = &rest[pos + key.len()..];
            continue;
        };
        let s = after_colon.trim_start();
        let Some(inner) = s.strip_prefix('"') else {
            rest = &rest[pos + key.len()..];
            continue;
        };
        let mut out = String::new();
        let bytes = inner.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' if i + 1 < bytes.len() => {
                    match bytes[i + 1] {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'u' if i + 5 < bytes.len() => {
                            if let Ok(hex) = core::str::from_utf8(&bytes[i + 2..i + 6]) {
                                if let Ok(v) = u16::from_str_radix(hex, 16) {
                                    if let Some(c) = char::from_u32(v as u32) {
                                        out.push(c);
                                    }
                                }
                            }
                            i += 4;
                        }
                        other => out.push(other as char),
                    }
                    i += 2;
                }
                b'"' => return Some(out),
                _ => {
                    let ch = inner[i..].chars().next()?;
                    out.push(ch);
                    i += ch.len_utf8();
                }
            }
        }
        return None;
    }
    None
}

pub fn build_egolite_omaha4_request() -> &'static str {
    r#"{"request":{"@os":"win","@updater":"egoupdater","acceptformat":"crx3,download,puff,run,xz,zucc","arch":"x64","dedup":"cr","domainjoined":false,"ismachine":false,"os":{"arch":"x64","platform":"Windows","version":"10.0.19045.0"},"prodversion":"0.6.6.28","protocol":"4.0","requestid":"{11111111-1111-1111-1111-111111111111}","sessionid":"{22222222-2222-2222-2222-222222222222}","updater":"EgoUpdater","updaterversion":"0.6.6.28","apps":[{"appid":"{712B23BF-E734-4038-BE42-D5736B6D9570}","ap":"-arch_x64-statsdef_1","enabled":true,"installdate":-1,"updatecheck":{},"version":"0.0.0.0"}]}}"#
}

pub const SLOT_PREFIX: &[u8] = b"UPGET_DEFAULT_ID:";
pub const SLOT_LEN: usize = 64;

/// 64-byte patchable sentinel in `.rodata`.
/// `build_upget_recipes.py` stamps `UPGET_DEFAULT_ID:<id>\0...` for each of the 23 `up-*`
/// store packages so every package launches UpGet focused directly on its exact upstream recipe!
#[used]
#[unsafe(no_mangle)]
#[cfg_attr(target_os = "none", link_section = ".rodata")]
pub static UPGET_DEFAULT_RECIPE: [u8; SLOT_LEN] = {
    let mut buf = [0u8; SLOT_LEN];
    let init = b"UPGET_DEFAULT_ID:upget";
    let mut i = 0;
    while i < init.len() {
        buf[i] = init[i];
        i += 1;
    }
    buf
};

/// Reads the 64-byte embedded sentinel using volatile byte reads so LTO cannot constant-fold it.
pub fn read_embedded_default_slot() -> [u8; SLOT_LEN] {
    let mut out = [0u8; SLOT_LEN];
    let base = core::ptr::addr_of!(UPGET_DEFAULT_RECIPE) as *const u8;
    for (i, dst) in out.iter_mut().enumerate() {
        // SAFETY: `i < SLOT_LEN == UPGET_DEFAULT_RECIPE.len()`.
        *dst = unsafe { core::ptr::read_volatile(base.add(i)) };
    }
    out
}

/// Parses a 64-byte `UPGET_DEFAULT_ID:<id>\0...` buffer and returns `<id>` when valid.
pub fn parse_default_recipe_slot(slot: &[u8]) -> Option<String> {
    let rest = slot.strip_prefix(SLOT_PREFIX)?;
    let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
    let s = core::str::from_utf8(&rest[..end]).ok()?.trim();
    if s.is_empty() {
        None
    } else {
        Some(String::from(s))
    }
}

/// Extracts `"id": "<value>"` from an optional `./recipe.json` file alongside the ELF.
pub fn parse_recipe_json_id(text: &str) -> Option<String> {
    let key = "\"id\"";
    let idx = text.find(key)?;
    let after = &text[idx + key.len()..];
    let colon = after.find(':')?;
    let val_area = after[colon + 1..].trim_start();
    let stripped = val_area.strip_prefix('"')?;
    let end_q = stripped.find('"')?;
    let id = stripped[..end_q].trim();
    if id.is_empty() {
        None
    } else {
        Some(String::from(id))
    }
}

// ============================================================================
// Installed Manifest Record (`/home/apps-upstream/<id>/.upget-installed.json`)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledRecord {
    pub id: String,
    pub version: String,
    pub sha256: String,
    pub files: u32,
    pub bytes: u64,
    pub entry: String,
    pub source_url: String,
}

impl InstalledRecord {
    pub fn to_json(&self) -> String {
        format!(
            "{{\n  \"schema\": \"freemodos.upget.installed.v1\",\n  \"id\": \"{}\",\n  \"version\": \"{}\",\n  \"sha256\": \"{}\",\n  \"files\": {},\n  \"bytes\": {},\n  \"entry\": \"{}\",\n  \"source_url\": \"{}\"\n}}\n",
            json_escape(&self.id),
            json_escape(&self.version),
            json_escape(&self.sha256),
            self.files,
            self.bytes,
            json_escape(&self.entry),
            json_escape(&self.source_url),
        )
    }

    pub fn parse_json(text: &str) -> Option<Self> {
        let id = extract_json_str(text, "id")?;
        let version = extract_json_str(text, "version").unwrap_or_default();
        let sha256 = extract_json_str(text, "sha256").unwrap_or_default();
        let entry = extract_json_str(text, "entry").unwrap_or_default();
        let source_url = extract_json_str(text, "source_url").unwrap_or_default();
        let files = extract_json_u64(text, "files").unwrap_or(0) as u32;
        let bytes = extract_json_u64(text, "bytes").unwrap_or(0);
        Some(Self {
            id,
            version,
            sha256,
            files,
            bytes,
            entry,
            source_url,
        })
    }
}

fn extract_json_str(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = text.find(&needle)?;
    let rest = &text[pos + needle.len()..];
    let colon = rest.find(':')?;
    let val = rest[colon + 1..].trim_start();
    let stripped = val.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = stripped.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(esc) = chars.next() {
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => out.push(other),
                }
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

fn extract_json_u64(text: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\"");
    let pos = text.find(&needle)?;
    let rest = &text[pos + needle.len()..];
    let colon = rest.find(':')?;
    let val = rest[colon + 1..].trim_start();
    let mut acc = 0u64;
    let mut any = false;
    for b in val.bytes() {
        if b.is_ascii_digit() {
            any = true;
            acc = acc.saturating_mul(10).saturating_add((b - b'0') as u64);
        } else {
            break;
        }
    }
    if any {
        Some(acc)
    } else {
        None
    }
}

// ============================================================================
// CLI Command Parser (Dual Mode: Headless CLI vs GUI)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliCommand {
    Gui { preselect: Option<String> },
    Help,
    List { json: bool },
    Info { id: String },
    Resolve { id: String },
    Install {
        id: String,
        accept_license: bool,
        local_path: Option<String>,
    },
    Verify { id: String },
    Launch { id: String, extra_args: Vec<String> },
    Remove { id: String },
    Error(String),
}

/// Tokenizes raw shell arguments (respecting `"..."` and `'...'` quoting) and ignores
/// FreeModOS desktop/runner launch flags (`markers=0`, `markers=1`, `gui=1`, `gui=0`).
pub fn parse_cli_args(raw: &[u8]) -> CliCommand {
    let text = core::str::from_utf8(raw).unwrap_or("").trim_matches('\0');
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_sq = false;
    let mut in_dq = false;
    let mut has_tok = false;

    for ch in text.chars() {
        if in_sq {
            if ch == '\'' {
                in_sq = false;
            } else {
                cur.push(ch);
            }
        } else if in_dq {
            if ch == '"' {
                in_dq = false;
            } else {
                cur.push(ch);
            }
        } else {
            match ch {
                '\'' => {
                    in_sq = true;
                    has_tok = true;
                }
                '"' => {
                    in_dq = true;
                    has_tok = true;
                }
                ' ' | '\t' | '\r' | '\n' => {
                    if has_tok {
                        tokens.push(core::mem::take(&mut cur));
                        has_tok = false;
                    }
                }
                c => {
                    cur.push(c);
                    has_tok = true;
                }
            }
        }
    }
    if has_tok {
        tokens.push(cur);
    }

    // Strip FreeModOS runtime launcher flags so GUI launch isn't misdetected as CLI!
    let args: Vec<String> = tokens
        .into_iter()
        .filter(|t| !matches!(t.as_str(), "markers=0" | "markers=1" | "gui=0" | "gui=1"))
        .collect();

    if args.is_empty() {
        return CliCommand::Gui { preselect: None };
    }

    match args[0].as_str() {
        "--gui" => {
            let preselect = args.get(1).cloned();
            CliCommand::Gui { preselect }
        }
        s if s.starts_with("--recipe=") => CliCommand::Gui {
            preselect: Some(String::from(&s["--recipe=".len()..])),
        },
        "-h" | "--help" | "help" => CliCommand::Help,
        "list" => {
            let json = args.get(1).map(|s| s.as_str()) == Some("--json");
            CliCommand::List { json }
        }
        "info" => match args.get(1) {
            Some(id) => CliCommand::Info { id: id.clone() },
            None => CliCommand::Error(String::from("usage: upget info <id>")),
        },
        "resolve" => match args.get(1) {
            Some(id) => CliCommand::Resolve { id: id.clone() },
            None => CliCommand::Error(String::from("usage: upget resolve <id>")),
        },
        "verify" => match args.get(1) {
            Some(id) => CliCommand::Verify { id: id.clone() },
            None => CliCommand::Error(String::from("usage: upget verify <id>")),
        },
        "remove" | "uninstall" => match args.get(1) {
            Some(id) => CliCommand::Remove { id: id.clone() },
            None => CliCommand::Error(String::from("usage: upget remove <id>")),
        },
        "launch" | "run" => match args.get(1) {
            Some(id) => CliCommand::Launch {
                id: id.clone(),
                extra_args: args[2..].to_vec(),
            },
            None => CliCommand::Error(String::from("usage: upget launch <id> [extra args...]")),
        },
        "install" => {
            let Some(id) = args.get(1) else {
                return CliCommand::Error(String::from(
                    "usage: upget install <id> --accept-license [--local /path/to/file]",
                ));
            };
            let mut accept_license = false;
            let mut local_path = None;
            let mut i = 2usize;
            while i < args.len() {
                match args[i].as_str() {
                    "--accept-license" | "--yes" | "-y" => accept_license = true,
                    "--local" => {
                        let Some(p) = args.get(i + 1) else {
                            return CliCommand::Error(String::from("--local requires a file path"));
                        };
                        local_path = Some(p.clone());
                        i += 1;
                    }
                    other if other.starts_with("--local=") => {
                        local_path = Some(String::from(&other["--local=".len()..]));
                    }
                    unknown => {
                        return CliCommand::Error(format!("unknown install option: {unknown}"));
                    }
                }
                i += 1;
            }
            CliCommand::Install {
                id: id.clone(),
                accept_license,
                local_path,
            }
        }
        other => CliCommand::Error(format!(
            "unknown subcommand '{other}'. Try: list | info | install | verify | launch | remove"
        )),
    }
}

// ============================================================================
// GUI State Model (heap-boxed in bare-metal UI, zero-float)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Search,
    LocalPath,
}

pub const VISIBLE_LIST_ROWS: usize = 9;
pub const MAX_LOG_LINES: usize = 48;

pub struct UpgetState {
    pub category: Category,
    pub tier_filter: TierFilter,
    pub search: String,
    pub selected_idx: usize,
    pub list_scroll: usize,
    pub consent: [bool; RECIPE_COUNT],
    pub installed: Vec<Option<InstalledRecord>>,
    pub local_path: String,
    pub focus: FocusField,
    pub busy: bool,
    pub progress_pct: u8,
    pub progress_label: String,
    pub status_line: String,
    pub logs: Vec<String>,
    pub launched_default_id: String,
    pub sem_log: SemanticLogger,
}

impl UpgetState {
    pub fn new(default_recipe_id: Option<&str>) -> Self {
        let mut selected_idx = 0usize;
        let mut launched_default_id = String::from("upget");
        if let Some(id) = default_recipe_id {
            if id != "upget" {
                if let Some(idx) = find_recipe_index(id) {
                    selected_idx = idx;
                    launched_default_id = String::from(id);
                }
            }
        }
        let default_local = format!("{DOWNLOADS_DIR}/{}", RECIPES[selected_idx].local_hint);
        let title = RECIPES[selected_idx].title;
        let status_line = if launched_default_id != "upget" {
            format!("Official upstream installer ready for {title} — check consent to download directly from vendor")
        } else {
            format!("UpGet Ready — {RECIPE_COUNT} official upstream recipes (direct vendor HTTPS, zero rehosting)")
        };

        let mut logs = Vec::with_capacity(16);
        logs.push(String::from(
            "[policy] UpGet downloads directly from official vendor HTTPS URLs — never rehosts third-party binaries.",
        ));
        logs.push(format!(
            "[ready] Selected {} ({}) -> install dir {}/{}",
            RECIPES[selected_idx].id,
            RECIPES[selected_idx].version,
            UPSTREAM_ROOT,
            RECIPES[selected_idx].id
        ));

        let mut sem_log = SemanticLogger::new("upget");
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
            "upget",
            &format!(
                "default={} sel={} recipes={}",
                launched_default_id, RECIPES[selected_idx].id, RECIPE_COUNT
            ),
        );

        let mut st = Self {
            category: Category::All,
            tier_filter: TierFilter::All,
            search: String::new(),
            selected_idx,
            list_scroll: 0,
            consent: [false; RECIPE_COUNT],
            installed: (0..RECIPE_COUNT).map(|_| None).collect(),
            local_path: default_local,
            focus: FocusField::None,
            busy: false,
            progress_pct: 0,
            progress_label: String::from("Idle — ready"),
            status_line,
            logs,
            launched_default_id,
            sem_log,
        };
        st.ensure_selected_visible();
        st
    }

    pub fn selected_recipe(&self) -> &'static Recipe {
        &RECIPES[self.selected_idx]
    }

    pub fn is_installed_idx(&self, idx: usize) -> bool {
        self.installed.get(idx).and_then(|o| o.as_ref()).is_some()
    }

    pub fn is_installed_id(&self, id: &str) -> bool {
        find_recipe_index(id)
            .map(|idx| self.is_installed_idx(idx))
            .unwrap_or(false)
    }

    pub fn installed_count(&self) -> usize {
        self.installed.iter().filter(|o| o.is_some()).count()
    }

    pub fn consent_checked(&self) -> bool {
        self.consent[self.selected_idx]
    }

    pub fn toggle_consent(&mut self) {
        self.consent[self.selected_idx] = !self.consent[self.selected_idx];
        let r = self.selected_recipe();
        if self.consent[self.selected_idx] {
            self.status_line = format!(
                "Consent granted for {} ({})",
                r.title, r.license
            );
            self.push_log(format!(
                "[consent] User agreed to official vendor download for {} ({})",
                r.id, r.publisher
            ));
        } else {
            self.status_line = format!("Consent cleared for {}", r.title);
        }
    }

    pub fn set_consent(&mut self, checked: bool) {
        self.consent[self.selected_idx] = checked;
    }

    pub fn missing_dependency(&self) -> Option<&'static str> {
        let r = self.selected_recipe();
        for &dep in r.deps {
            if !self.is_installed_id(dep) {
                return Some(dep);
            }
        }
        None
    }

    pub fn filtered_indices(&self) -> Vec<usize> {
        let q = self.search.trim().to_ascii_lowercase();
        let mut out = Vec::with_capacity(RECIPE_COUNT);
        for (i, r) in RECIPES.iter().enumerate() {
            if !self.category.matches(r.category) {
                continue;
            }
            if !self.tier_filter.matches(r.tier) {
                continue;
            }
            if !q.is_empty() {
                let matched = r.id.to_ascii_lowercase().contains(&q)
                    || r.title.to_ascii_lowercase().contains(&q)
                    || r.publisher.to_ascii_lowercase().contains(&q)
                    || r.license.to_ascii_lowercase().contains(&q);
                if !matched {
                    continue;
                }
            }
            out.push(i);
        }
        out
    }

    pub fn select_by_index(&mut self, idx: usize) {
        if idx < RECIPE_COUNT {
            self.selected_idx = idx;
            let r = &RECIPES[idx];
            self.local_path = format!("{DOWNLOADS_DIR}/{}", r.local_hint);
            self.status_line = format!(
                "{} {} ({}) — {}",
                r.title,
                r.version,
                r.tier.label(),
                if self.is_installed_idx(idx) {
                    "Installed"
                } else {
                    "Not Installed"
                }
            );
            self.ensure_selected_visible();
        }
    }

    pub fn select_by_id(&mut self, id: &str) -> bool {
        if let Some(idx) = find_recipe_index(id) {
            self.category = Category::All;
            self.tier_filter = TierFilter::All;
            self.search.clear();
            self.select_by_index(idx);
            true
        } else {
            false
        }
    }

    pub fn set_category(&mut self, cat: Category) {
        self.category = cat;
        self.list_scroll = 0;
        let vis = self.filtered_indices();
        if !vis.contains(&self.selected_idx) {
            if let Some(&first) = vis.first() {
                self.select_by_index(first);
            }
        } else {
            self.ensure_selected_visible();
        }
        self.status_line = format!("Category: {} ({} recipes)", cat.label(), vis.len());
    }

    pub fn set_tier_filter(&mut self, tf: TierFilter) {
        self.tier_filter = tf;
        self.list_scroll = 0;
        let vis = self.filtered_indices();
        if !vis.contains(&self.selected_idx) {
            if let Some(&first) = vis.first() {
                self.select_by_index(first);
            }
        } else {
            self.ensure_selected_visible();
        }
        self.status_line = format!("Tier filter: {} ({} recipes)", tf.label(), vis.len());
    }

    pub fn set_search(&mut self, q: &str) {
        self.search.clear();
        for ch in q.chars().take(48) {
            if !ch.is_control() {
                self.search.push(ch);
            }
        }
        self.list_scroll = 0;
        let vis = self.filtered_indices();
        if !vis.contains(&self.selected_idx) {
            if let Some(&first) = vis.first() {
                self.select_by_index(first);
            }
        }
    }

    pub fn step_selection(&mut self, delta: isize) {
        let vis = self.filtered_indices();
        if vis.is_empty() {
            return;
        }
        let cur_pos = vis.iter().position(|&i| i == self.selected_idx).unwrap_or(0);
        let next_pos = if delta < 0 {
            cur_pos.saturating_sub((-delta) as usize)
        } else {
            (cur_pos + delta as usize).min(vis.len() - 1)
        };
        self.select_by_index(vis[next_pos]);
    }

    pub fn scroll_list(&mut self, delta: isize) {
        let vis = self.filtered_indices();
        let max_scroll = vis.len().saturating_sub(VISIBLE_LIST_ROWS);
        if delta < 0 {
            self.list_scroll = self.list_scroll.saturating_sub((-delta) as usize);
        } else {
            self.list_scroll = (self.list_scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn ensure_selected_visible(&mut self) {
        let vis = self.filtered_indices();
        if let Some(pos) = vis.iter().position(|&i| i == self.selected_idx) {
            if pos < self.list_scroll {
                self.list_scroll = pos;
            } else if pos >= self.list_scroll + VISIBLE_LIST_ROWS {
                self.list_scroll = pos + 1 - VISIBLE_LIST_ROWS;
            }
        }
        let max_scroll = vis.len().saturating_sub(VISIBLE_LIST_ROWS);
        if self.list_scroll > max_scroll {
            self.list_scroll = max_scroll;
        }
    }

    pub fn push_log(&mut self, msg: String) {
        if self.logs.len() >= MAX_LOG_LINES {
            self.logs.remove(0);
        }
        self.logs.push(msg);
    }

    pub fn clear_logs(&mut self) {
        self.logs.clear();
        self.logs.push(String::from("[log] Cleared activity log."));
    }

    pub fn mark_installed(&mut self, idx: usize, rec: InstalledRecord) {
        if idx < RECIPE_COUNT {
            self.installed[idx] = Some(rec);
        }
    }

    pub fn mark_removed(&mut self, idx: usize) {
        if idx < RECIPE_COUNT {
            self.installed[idx] = None;
        }
    }

    pub fn format_cli_list(&self) -> String {
        let mut out = String::new();
        out.push_str("ID                  VERSION      TIER           STATUS      TITLE\n");
        out.push_str("--------------------------------------------------------------------------------\n");
        for (i, r) in RECIPES.iter().enumerate() {
            let st = if self.is_installed_idx(i) {
                "installed"
            } else {
                "available"
            };
            out.push_str(&format!(
                "{:<19} {:<12} {:<14} {:<11} {}\n",
                r.id,
                r.version,
                r.tier.short_badge(),
                st,
                r.title
            ));
        }
        out
    }

    pub fn format_cli_info(id: &str) -> Result<String, String> {
        let Some(r) = find_recipe(id) else {
            return Err(format!("unknown recipe id: {id}"));
        };
        Ok(crate::catalog::recipe_to_json(r))
    }
}

pub fn format_bytes_human(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        let gb_tenths = bytes / (1024 * 1024 * 102);
        format!("{}.{} GiB", gb_tenths / 10, gb_tenths % 10)
    } else if bytes >= 1024 * 1024 {
        let mb_tenths = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MiB", mb_tenths / 10, mb_tenths % 10)
    } else if bytes >= 1024 {
        format!("{} KiB", bytes / 1024)
    } else {
        format!("{bytes} B")
    }
}

/// Integer percentage helper (0..=100, zero floats!).
pub fn calc_pct(done: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    let p = done.saturating_mul(100) / total;
    p.min(100) as u8
}

// ============================================================================
// UTF-8-Safe Pixel-Width Text Fitting & Word-Wrapping Helpers (Zero-Float)
// ============================================================================

/// Truncates `text` cleanly with `"..."` so `measure(result) <= max_w` (UTF-8 safe).
pub fn truncate_ellipsis_with<F: FnMut(&str) -> i32>(
    text: &str,
    max_w: i32,
    mut measure: F,
) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if measure(text) <= max_w {
        return String::from(text);
    }
    if measure("...") > max_w {
        if measure(".") <= max_w {
            return String::from(".");
        }
        return String::new();
    }
    let ends: Vec<usize> = text
        .char_indices()
        .map(|(i, ch)| i + ch.len_utf8())
        .collect();
    let mut lo = 0usize;
    let mut hi = ends.len();
    let mut best = 0usize;
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        let prefix = text[..ends[mid - 1]].trim_end();
        let cand = format!("{prefix}...");
        if measure(&cand) <= max_w {
            best = mid;
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if best == 0 {
        String::from("...")
    } else {
        let prefix = text[..ends[best - 1]].trim_end();
        format!("{prefix}...")
    }
}

/// Ellipsizes `text` in the middle (`prefix...suffix`) so both domain/start AND filename/tail
/// remain visible within `max_w` (UTF-8 safe).
pub fn middle_ellipsis_with<F: FnMut(&str) -> i32>(
    text: &str,
    max_w: i32,
    mut measure: F,
) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if measure(text) <= max_w {
        return String::from(text);
    }
    if measure("...") > max_w {
        return truncate_ellipsis_with(text, max_w, measure);
    }
    let mut starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let n = starts.len();
    starts.push(text.len());

    let mut lo = 0usize;
    let mut hi = n.saturating_sub(1);
    let mut best_k = 0usize;
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        let left_chars = ((mid * 55 + 50) / 100).min(mid);
        let right_chars = mid - left_chars;
        let cand = format!(
            "{}...{}",
            &text[..starts[left_chars]],
            &text[starts[n - right_chars]..]
        );
        if measure(&cand) <= max_w {
            best_k = mid;
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if best_k == 0 {
        String::from("...")
    } else {
        let left_chars = ((best_k * 55 + 50) / 100).min(best_k);
        let right_chars = best_k - left_chars;
        format!(
            "{}...{}",
            &text[..starts[left_chars]],
            &text[starts[n - right_chars]..]
        )
    }
}

/// Tail-clips single-line editable text so the right end stays visible when focused (UTF-8 safe).
pub fn tail_fit_with<F: FnMut(&str) -> i32>(text: &str, max_w: i32, mut measure: F) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if measure(text) <= max_w {
        return String::from(text);
    }
    let mut starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let n = starts.len();
    starts.push(text.len());
    let mut lo = 0usize;
    let mut hi = n;
    let mut best = n;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if measure(&text[starts[mid]..]) <= max_w {
            best = mid;
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    String::from(&text[starts[best]..])
}

/// Word-wraps `text` into at most `max_lines` lines each within `max_w` pixels (UTF-8 safe).
/// If text overflows `max_lines`, the final line ends cleanly with `"..."`.
pub fn wrap_words_to_width_with<F: FnMut(&str) -> i32>(
    text: &str,
    max_w: i32,
    max_lines: usize,
    mut measure: F,
) -> Vec<String> {
    if max_lines == 0 || max_w <= 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::with_capacity(max_lines);
    let paragraphs: Vec<&str> = text.split('\n').collect();

    for (p_idx, raw_para) in paragraphs.iter().enumerate() {
        if lines.len() >= max_lines {
            break;
        }
        let mut rem = raw_para.trim();
        if rem.is_empty() {
            lines.push(String::new());
            continue;
        }
        while !rem.is_empty() && lines.len() < max_lines {
            let is_last_line = lines.len() + 1 == max_lines;
            let has_more_paras = p_idx + 1 < paragraphs.len();

            if measure(rem) <= max_w {
                if is_last_line && has_more_paras {
                    let with_ell = format!("{rem}...");
                    if measure(&with_ell) <= max_w {
                        lines.push(with_ell);
                    } else {
                        lines.push(truncate_ellipsis_with(rem, max_w, &mut measure));
                    }
                } else {
                    lines.push(String::from(rem));
                }
                break;
            }

            if is_last_line {
                lines.push(truncate_ellipsis_with(rem, max_w, &mut measure));
                break;
            }

            // Binary-search max char count that fits within max_w
            let ends: Vec<usize> = rem
                .char_indices()
                .map(|(i, ch)| i + ch.len_utf8())
                .collect();
            let mut lo = 0usize;
            let mut hi = ends.len();
            let mut best = 0usize;
            while lo < hi {
                let mid = lo + (hi - lo + 1) / 2;
                if measure(&rem[..ends[mid - 1]]) <= max_w {
                    best = mid;
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            let fit_bytes = if best == 0 { ends[0] } else { ends[best - 1] };

            let (line_slice, next_rem) = if fit_bytes >= rem.len() {
                (rem, "")
            } else if rem[fit_bytes..].starts_with(' ') || rem[fit_bytes..].starts_with('\t') {
                (rem[..fit_bytes].trim_end(), rem[fit_bytes..].trim_start())
            } else if let Some(ws) = rem[..fit_bytes].rfind(|c: char| c == ' ' || c == '\t') {
                if ws > 0 {
                    (rem[..ws].trim_end(), rem[ws..].trim_start())
                } else {
                    (&rem[..fit_bytes], rem[fit_bytes..].trim_start())
                }
            } else {
                // Single token wider than max_w: prefer breaking after '/', '-', or '_' in second half
                let half = fit_bytes / 2;
                let break_at = rem[..fit_bytes]
                    .rfind(|c: char| matches!(c, '/' | '-' | '_'))
                    .map(|idx| idx + 1)
                    .filter(|&idx| idx > half && idx < fit_bytes)
                    .unwrap_or(fit_bytes);
                (&rem[..break_at], rem[break_at..].trim_start())
            };

            lines.push(String::from(line_slice));
            rem = next_rem;
        }
    }

    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Formats compact version-first sidebar subtitle so version is never clipped away.
pub fn format_sidebar_subtitle(publisher: &str, version: &str) -> String {
    if version == "stable" || version == "latest" {
        format!("{version} · {publisher}")
    } else {
        format!("v{version} · {publisher}")
    }
}

/// Formats the header metadata line so version, size, and package kind NEVER clip off the right edge.
pub fn format_meta_line_with<F: FnMut(&str) -> i32>(
    publisher: &str,
    license: &str,
    version: &str,
    size_mb: u32,
    pkg_short: &str,
    max_w: i32,
    mut measure: F,
) -> String {
    let ver = if version == "stable" || version == "latest" {
        String::from(version)
    } else {
        format!("v{version}")
    };
    let tail = format!("{ver} · ~{size_mb} MiB · {pkg_short}");
    let full = format!("{publisher} · {license} · {tail}");
    if measure(&full) <= max_w {
        return full;
    }
    let sep = " · ";
    let tail_with_sep = format!("{sep}{tail}");
    let reserved = measure(&tail_with_sep);
    if reserved + 24 < max_w {
        let left_raw = format!("{publisher} · {license}");
        let left_fit = truncate_ellipsis_with(&left_raw, max_w - reserved, &mut measure);
        let combined = format!("{left_fit}{tail_with_sep}");
        if measure(&combined) <= max_w {
            return combined;
        }
    }
    truncate_ellipsis_with(&full, max_w, measure)
}
