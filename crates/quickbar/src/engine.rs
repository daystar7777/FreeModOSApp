//! QuickBar core state, live OS app & `/home` file discovery, fuzzy search pipeline,
//! snippet CRUD, deterministic layout geometry, hit-testing, and host-testable intents.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;
use studio_io::FsBackend;

use crate::calc::{self, InstantResult};
use crate::fuzzy;
use crate::model::{
    self, AppEntry, AppSource, FileEntry, QuickBarConfig, Scope, Snippet, ThemeMode, ToolAction,
    ToolEntry, CONFIG_PATH, CONFIG_TMP_PATH, EXPORT_JSON_PATH, EXPORT_MD_PATH,
};

pub const WIN_W: u32 = 860;
pub const WIN_H: u32 = 560;
pub const WIN_X: i32 = 82;
pub const WIN_Y: i32 = 64;

pub const MAX_VIS_ROWS_FULL: usize = 8;
pub const MAX_VIS_ROWS_INSTANT: usize = 6;
pub const MAX_FILE_SCAN: usize = 128;

/// Cross-target timestamp in milliseconds (pure integer, zero float).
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

pub const QUICK_CHIPS: [(&str, &str); 6] = [
    ("(128+256)*4", "(128 + 256) * 4"),
    ("100 km to mi", "100 km to mi"),
    ("72 f to c", "72 f to c"),
    ("256 mib to mb", "256 mib to mb"),
    ("#38BDF8", "#38BDF8"),
    ("0xFF", "0xFF"),
];

pub const DOCK_COUNT: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockItemKind {
    App {
        label: &'static str,
        exec_path: &'static str,
        args: &'static str,
    },
    SnippetAlias {
        label: &'static str,
        alias: &'static str,
    },
}

pub const DOCK_ITEMS: [DockItemKind; DOCK_COUNT] = [
    DockItemKind::App {
        label: "Terminal",
        exec_path: "/bin/term.elf",
        args: "",
    },
    DockItemKind::App {
        label: "Files",
        exec_path: "/bin/explorer.elf",
        args: "/home",
    },
    DockItemKind::App {
        label: "App Store",
        exec_path: "/bin/store.elf",
        args: "",
    },
    DockItemKind::App {
        label: "Settings",
        exec_path: "/bin/settings.elf",
        args: "",
    },
    DockItemKind::SnippetAlias {
        label: "pkg sync",
        alias: "pkgsync",
    },
    DockItemKind::SnippetAlias {
        label: "ui-tree",
        alias: "uitree",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UtilityBtn {
    Rescan,
    Save,
    Load,
    ExportJson,
    ExportMd,
    Theme,
}

impl UtilityBtn {
    pub const ALL: [UtilityBtn; 6] = [
        UtilityBtn::Rescan,
        UtilityBtn::Save,
        UtilityBtn::Load,
        UtilityBtn::ExportJson,
        UtilityBtn::ExportMd,
        UtilityBtn::Theme,
    ];

    pub fn label(self) -> &'static str {
        match self {
            UtilityBtn::Rescan => "Rescan",
            UtilityBtn::Save => "Save",
            UtilityBtn::Load => "Load",
            UtilityBtn::ExportJson => "JSON",
            UtilityBtn::ExportMd => "MD",
            UtilityBtn::Theme => "Theme",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorBtn {
    Exec,
    CopyPrimary,
    CopyAlt,
    PinToggle,
    EditSnippet,
    DeleteSnippet,
}

impl InspectorBtn {
    pub const ALL: [InspectorBtn; 6] = [
        InspectorBtn::Exec,
        InspectorBtn::CopyPrimary,
        InspectorBtn::CopyAlt,
        InspectorBtn::PinToggle,
        InspectorBtn::EditSnippet,
        InspectorBtn::DeleteSnippet,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    Query,
    SnippetTitle,
    SnippetAlias,
    SnippetCategory,
    SnippetBody,
}

impl FocusField {
    pub fn next_form_field(self) -> Self {
        match self {
            FocusField::Query => FocusField::SnippetTitle,
            FocusField::SnippetTitle => FocusField::SnippetAlias,
            FocusField::SnippetAlias => FocusField::SnippetCategory,
            FocusField::SnippetCategory => FocusField::SnippetBody,
            FocusField::SnippetBody => FocusField::Query,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    ScopeTab(usize),
    Utility(UtilityBtn),
    QueryInput,
    ClearQuery,
    RunPrimary,
    CopyPrimary,
    QuickChip(usize),
    InstantCopyPrimary,
    InstantCopyAlt,
    ScrollUp,
    ScrollDown,
    ResultRow(usize),
    Inspector(InspectorBtn),
    SnipTitleInput,
    SnipAliasInput,
    SnipCatInput,
    SnipBodyInput,
    SnipWorkflowChk,
    SnipPinnedChk,
    SnipSaveBtn,
    SnipResetBtn,
    DockBtn(usize),
}

/// Reference to a concrete matched item in the search results list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultRef {
    App(usize),
    File(usize),
    Snippet(u32),
    Tool(usize),
}

/// One scored row displayed in the command palette list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub item: ResultRef,
    pub score: i32,
    pub badge: &'static str,
    pub title: String,
    pub subtitle: String,
    pub right_tag: String,
    pub pinned: bool,
    pub matched_chars: Vec<usize>,
}

/// Side effect emitted by pure engine actions for the OS shell or host test harness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionEffect {
    None,
    LaunchApp {
        path: String,
        args: String,
        cwd: String,
        label: String,
    },
    CopyClipboard {
        text: String,
        label: String,
    },
    RescanOs,
    SaveConfig,
    LoadConfig,
    ExportJson,
    ExportMarkdown,
}

/// Deterministic pixel layout for the `860x560` QuickBar window.
pub struct Layout;

impl Layout {
    pub fn app_ctl_rect() -> Rect {
        Rect::from_xywh(0, 0, WIN_W as i32, 32)
    }

    pub fn results_scroll_rect(has_instant: bool) -> Rect {
        if has_instant {
            Rect::from_xywh(14, 250, 496, 238)
        } else {
            Rect::from_xywh(14, 170, 496, 318)
        }
    }

    pub fn scope_tab_rect(idx: usize) -> Rect {
        const WIDTHS: [i32; 5] = [62, 74, 72, 92, 72];
        let mut x = 14;
        for &w in WIDTHS.iter().take(idx) {
            x += w + 4;
        }
        let w = WIDTHS.get(idx).copied().unwrap_or(70);
        Rect::from_xywh(x, 36, w, 26)
    }

    pub fn utility_btn_rect(idx: usize) -> Rect {
        const WIDTHS: [i32; 6] = [64, 52, 52, 54, 48, 64];
        let total: i32 = WIDTHS.iter().sum::<i32>() + 5 * 4;
        let mut x = 846 - total;
        for &w in WIDTHS.iter().take(idx) {
            x += w + 4;
        }
        let w = WIDTHS.get(idx).copied().unwrap_or(56);
        Rect::from_xywh(x, 36, w, 26)
    }

    pub fn query_input_rect() -> Rect {
        Rect::from_xywh(14, 68, 620, 42)
    }

    pub fn clear_query_rect() -> Rect {
        Rect::from_xywh(640, 68, 32, 42)
    }

    pub fn run_primary_rect() -> Rect {
        Rect::from_xywh(678, 68, 86, 42)
    }

    pub fn copy_primary_rect() -> Rect {
        Rect::from_xywh(770, 68, 76, 42)
    }

    pub fn quick_chip_rect(idx: usize) -> Rect {
        const WIDTHS: [i32; 6] = [112, 108, 82, 114, 82, 62];
        let mut x = 14;
        for &w in WIDTHS.iter().take(idx) {
            x += w + 6;
        }
        let w = WIDTHS.get(idx).copied().unwrap_or(80);
        Rect::from_xywh(x, 116, w, 24)
    }

    pub fn match_pill_rect() -> Rect {
        Rect::from_xywh(604, 116, 242, 24)
    }

    pub fn instant_card_rect() -> Rect {
        Rect::from_xywh(14, 146, 496, 78)
    }

    pub fn instant_copy_primary_rect() -> Rect {
        Rect::from_xywh(358, 194, 70, 22)
    }

    pub fn instant_copy_alt_rect() -> Rect {
        Rect::from_xywh(434, 194, 68, 22)
    }

    pub fn list_header_rect(has_instant: bool) -> Rect {
        let y = if has_instant { 228 } else { 146 };
        Rect::from_xywh(14, y, 434, 20)
    }

    pub fn scroll_up_rect(has_instant: bool) -> Rect {
        let y = if has_instant { 228 } else { 146 };
        Rect::from_xywh(456, y, 24, 20)
    }

    pub fn scroll_down_rect(has_instant: bool) -> Rect {
        let y = if has_instant { 228 } else { 146 };
        Rect::from_xywh(484, y, 26, 20)
    }

    pub fn result_row_rect(vis_idx: usize, has_instant: bool) -> Rect {
        let base_y = if has_instant { 250 } else { 170 };
        let y = base_y + (vis_idx as i32) * 40;
        Rect::from_xywh(14, y, 496, 38)
    }

    pub fn results_area_rect() -> Rect {
        Rect::from_xywh(14, 146, 496, 344)
    }

    pub fn inspector_card_rect() -> Rect {
        Rect::from_xywh(518, 146, 328, 158)
    }

    pub fn inspector_btn_rect(idx: usize) -> Rect {
        let row = idx / 3;
        let col = idx % 3;
        let x = 526 + (col as i32) * 106;
        let y = 248 + (row as i32) * 26;
        Rect::from_xywh(x, y, 100, 22)
    }

    pub fn composer_card_rect() -> Rect {
        Rect::from_xywh(518, 310, 328, 180)
    }

    pub fn snip_title_rect() -> Rect {
        Rect::from_xywh(526, 336, 312, 24)
    }

    pub fn snip_alias_rect() -> Rect {
        Rect::from_xywh(526, 366, 146, 24)
    }

    pub fn snip_cat_rect() -> Rect {
        Rect::from_xywh(678, 366, 160, 24)
    }

    pub fn snip_body_rect() -> Rect {
        Rect::from_xywh(526, 396, 312, 32)
    }

    pub fn snip_workflow_chk_rect() -> Rect {
        Rect::from_xywh(526, 434, 146, 22)
    }

    pub fn snip_pinned_chk_rect() -> Rect {
        Rect::from_xywh(678, 434, 160, 22)
    }

    pub fn snip_save_btn_rect() -> Rect {
        Rect::from_xywh(526, 460, 200, 24)
    }

    pub fn snip_reset_btn_rect() -> Rect {
        Rect::from_xywh(732, 460, 106, 24)
    }

    pub fn dock_btn_rect(idx: usize) -> Rect {
        let w = 134;
        let gap = 5;
        let x = 14 + (idx as i32) * (w + gap);
        Rect::from_xywh(x, 496, w, 28)
    }

    pub fn status_left_rect() -> Rect {
        Rect::from_xywh(14, 530, 452, 24)
    }

    pub fn status_right_rect() -> Rect {
        Rect::from_xywh(470, 530, 376, 24)
    }
}

/// Main QuickBar application state (always heap-boxed via `QuickBarState::new_boxed`).
pub struct QuickBarState {
    pub config: QuickBarConfig,
    pub scope: Scope,
    pub query: String,
    pub focus: FocusField,
    pub apps: Vec<AppEntry>,
    pub files: Vec<FileEntry>,
    pub tools: Vec<ToolEntry>,
    pub instant: Option<InstantResult>,
    pub hits: Vec<SearchHit>,
    pub selected: usize,
    pub scroll: usize,

    // Custom snippet / workflow composer form
    pub editing_snippet_id: Option<u32>,
    pub form_title: String,
    pub form_alias: String,
    pub form_category: String,
    pub form_body: String,
    pub form_is_workflow: bool,
    pub form_pinned: bool,

    // Feedback & telemetry
    pub last_clipboard: String,
    pub status_text: String,
    pub status_is_err: bool,
    pub sem_log: SemanticLogger,
}

impl QuickBarState {
    pub fn new() -> Self {
        let config = QuickBarConfig::default_config();
        let scope = config.default_scope;
        let mut sem_log = SemanticLogger::new("quickbar");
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
            "quickbar",
            "scope=all",
        );
        let mut st = Self {
            config,
            scope,
            query: String::new(),
            focus: FocusField::Query,
            apps: model::builtin_apps(),
            files: Vec::new(),
            tools: model::builtin_tools(),
            instant: None,
            hits: Vec::new(),
            selected: 0,
            scroll: 0,
            editing_snippet_id: None,
            form_title: String::new(),
            form_alias: String::new(),
            form_category: String::from("Custom"),
            form_body: String::new(),
            form_is_workflow: true,
            form_pinned: false,
            last_clipboard: String::new(),
            status_text: String::from(
                "Ready — Type an app, file, math expr, unit conversion, #color, or snippet alias",
            ),
            status_is_err: false,
            sem_log,
        };
        st.rebuild_results();
        st
    }

    pub fn new_boxed() -> Box<Self> {
        Box::new(Self::new())
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_err: bool) {
        self.status_text = msg.into();
        self.status_is_err = is_err;
    }

    pub fn visible_rows_cap(&self) -> usize {
        if self.instant.is_some() {
            MAX_VIS_ROWS_INSTANT
        } else {
            MAX_VIS_ROWS_FULL
        }
    }

    // =======================================================================
    // Live OS Discovery: `/home/apps/*/manifest.txt`, `/bin/*.elf`, `/home`
    // =======================================================================

    pub fn rescan_os<F: FsBackend>(&mut self, fs: &F) {
        let mut apps = Vec::new();
        let mut seen_paths: Vec<String> = Vec::new();

        // 1. Scan installed packages under `/home/apps/*/manifest.txt`
        if let Ok(entries) = fs.list_dir("/home/apps") {
            let mut dirs: Vec<String> = entries
                .into_iter()
                .filter(|e| e.is_dir && !e.name.starts_with('.'))
                .map(|e| e.name)
                .collect();
            dirs.sort();
            for dir in dirs {
                let mpath = format!("/home/apps/{dir}/manifest.txt");
                if let Ok(bytes) = fs.read_file(&mpath, 16 * 1024) {
                    if let Ok(txt) = core::str::from_utf8(&bytes) {
                        if let Some(entry) = model::parse_app_manifest(&dir, txt) {
                            if !seen_paths.contains(&entry.exec_path) {
                                seen_paths.push(entry.exec_path.clone());
                                apps.push(entry);
                            }
                        }
                    }
                }
            }
        }

        // 2. Merge curated built-in launcher catalog (preserving known friendly names)
        let mut builtins = model::builtin_apps();
        // Check if `/bin/browser.elf` exists when `/bin/hbrowser.elf` does not
        let bin_entries = fs.list_dir("/bin").unwrap_or_default();
        let has_hbrowser = bin_entries
            .iter()
            .any(|e| !e.is_dir && e.name.eq_ignore_ascii_case("hbrowser.elf"));
        let has_browser = bin_entries
            .iter()
            .any(|e| !e.is_dir && e.name.eq_ignore_ascii_case("browser.elf"));
        if !has_hbrowser && has_browser {
            for app in &mut builtins {
                if app.id == "hbrowser" {
                    app.exec_path = String::from("/bin/browser.elf");
                }
            }
        }
        for b in builtins {
            if !seen_paths.contains(&b.exec_path) {
                seen_paths.push(b.exec_path.clone());
                apps.push(b);
            }
        }

        // 3. Scan `/bin/*.elf` for any extra system binaries
        let mut bins: Vec<String> = bin_entries
            .into_iter()
            .filter(|e| !e.is_dir && e.name.to_ascii_lowercase().ends_with(".elf"))
            .map(|e| e.name)
            .collect();
        bins.sort();
        for fname in bins {
            let full = format!("/bin/{fname}");
            if seen_paths.contains(&full) {
                continue;
            }
            let stem = fname.strip_suffix(".elf").unwrap_or(&fname);
            // Skip internal background daemons from cluttering launcher
            if matches!(
                stem,
                "init" | "compsrv" | "netsrv" | "pkgd" | "sshd" | "peldr" | "desktop" | "greeter"
            ) {
                continue;
            }
            seen_paths.push(full.clone());
            apps.push(AppEntry {
                id: String::from(stem),
                name: model::capitalize_slug(stem),
                summary: format!("System binary ({full})"),
                exec_path: full,
                args: String::new(),
                cwd: String::from("/home"),
                category: String::from("System"),
                keywords: format!("{stem} bin elf system"),
                source: AppSource::SystemBin,
            });
        }
        self.apps = apps;

        // 4. Scan `/home`, `/home/Documents`, and `/home/Downloads`
        let mut files = Vec::new();
        let mut seen_files: Vec<String> = Vec::new();
        for dir in ["/home", "/home/Documents", "/home/Downloads"] {
            if files.len() >= MAX_FILE_SCAN {
                break;
            }
            if let Ok(list) = fs.list_dir(dir) {
                let mut sorted = list;
                sorted.sort_by(|a, b| a.is_dir.cmp(&b.is_dir).reverse().then(a.name.cmp(&b.name)));
                for item in sorted {
                    if files.len() >= MAX_FILE_SCAN {
                        break;
                    }
                    if item.name.starts_with('.') {
                        continue;
                    }
                    let path = format!("{dir}/{}", item.name);
                    if seen_files.contains(&path) {
                        continue;
                    }
                    seen_files.push(path.clone());
                    let ext = if item.is_dir {
                        String::from("dir")
                    } else {
                        item.name
                            .rsplit_once('.')
                            .map(|(_, e)| e.to_ascii_lowercase())
                            .unwrap_or_default()
                    };
                    files.push(FileEntry {
                        name: item.name,
                        path,
                        is_dir: item.is_dir,
                        size: item.size,
                        ext,
                    });
                }
            }
        }
        self.files = files;

        self.rebuild_results();
        self.set_status(
            format!(
                "Indexed {} apps, {} /home files, {} snippets",
                self.apps.len(),
                self.files.len(),
                self.config.snippets.len()
            ),
            false,
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "os.rescan",
            "/home",
            &format!("{} apps {} files", self.apps.len(), self.files.len()),
        );
    }

    // =======================================================================
    // Config Persistence & Exports
    // =======================================================================

    pub fn save_config<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        let ts = now_ms();
        let json = model::serialize_config_json(&self.config);
        match model::write_file_atomic(fs, CONFIG_PATH, CONFIG_TMP_PATH, json.as_bytes()) {
            Ok(()) => {
                self.set_status(
                    format!("Saved config atomically ({} bytes) -> {CONFIG_PATH}", json.len()),
                    false,
                );
                self.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "config.save",
                    CONFIG_PATH,
                    &format!("{}B {} snips", json.len(), self.config.snippets.len()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Save config failed: {e}"), true);
                self.sem_log
                    .log_error(ts, 16, "config.save", CONFIG_PATH, &e);
                false
            }
        }
    }

    pub fn load_config<F: FsBackend>(&mut self, fs: &F) -> bool {
        let ts = now_ms();
        match fs.read_file(CONFIG_PATH, 256 * 1024) {
            Ok(bytes) => match core::str::from_utf8(&bytes) {
                Ok(txt) => match model::parse_config_json(txt) {
                    Ok(cfg) => {
                        self.scope = cfg.default_scope;
                        self.config = cfg;
                        self.rebuild_results();
                        self.set_status(
                            format!(
                                "Loaded {} snippets from {CONFIG_PATH}",
                                self.config.snippets.len()
                            ),
                            false,
                        );
                        self.sem_log.log_file(
                            ts,
                            LogActor::App,
                            "config.load",
                            CONFIG_PATH,
                            &format!("{} snips", self.config.snippets.len()),
                        );
                        true
                    }
                    Err(e) => {
                        self.set_status(format!("Parse config failed: {e}"), true);
                        self.sem_log
                            .log_error(ts, 17, "config.load", CONFIG_PATH, &e);
                        false
                    }
                },
                Err(_) => {
                    self.set_status("Config file is not valid UTF-8", true);
                    self.sem_log
                        .log_error(ts, 17, "config.load", CONFIG_PATH, "invalid utf-8");
                    false
                }
            },
            Err(e) => {
                self.set_status(format!("No saved config yet ({e})"), true);
                false
            }
        }
    }

    pub fn export_config_json<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        let ts = now_ms();
        let json = model::serialize_config_json(&self.config);
        match fs.write_file(EXPORT_JSON_PATH, json.as_bytes()) {
            Ok(()) => {
                self.set_status(
                    format!("Exported {} bytes -> {EXPORT_JSON_PATH}", json.len()),
                    false,
                );
                self.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "export.json",
                    EXPORT_JSON_PATH,
                    &format!("{}B", json.len()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("JSON export failed: {e}"), true);
                self.sem_log
                    .log_error(ts, 18, "export.json", EXPORT_JSON_PATH, &e);
                false
            }
        }
    }

    pub fn export_workflows_md<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        let ts = now_ms();
        let md = model::export_workflows_markdown(&self.config, self.apps.len(), self.files.len());
        match fs.write_file(EXPORT_MD_PATH, md.as_bytes()) {
            Ok(()) => {
                self.set_status(
                    format!("Exported {} bytes -> {EXPORT_MD_PATH}", md.len()),
                    false,
                );
                self.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "export.md",
                    EXPORT_MD_PATH,
                    &format!("{}B", md.len()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Markdown export failed: {e}"), true);
                self.sem_log
                    .log_error(ts, 19, "export.md", EXPORT_MD_PATH, &e);
                false
            }
        }
    }

    // =======================================================================
    // Instant Search, Fuzzy Scoring & Ranking
    // =======================================================================

    pub fn set_query(&mut self, text: impl Into<String>) {
        self.query = text.into();
        self.selected = 0;
        self.scroll = 0;
        self.rebuild_results();
    }

    pub fn set_scope(&mut self, scope: Scope) {
        self.scope = scope;
        self.selected = 0;
        self.scroll = 0;
        self.rebuild_results();
        self.set_status(format!("Scope -> {}", scope.label()), false);
    }

    pub fn record_recent_query(&mut self) {
        let q = self.query.trim();
        if q.len() < 2 {
            return;
        }
        let owned = String::from(q);
        self.config.recent_queries.retain(|r| r != &owned);
        self.config.recent_queries.insert(0, owned);
        if self.config.recent_queries.len() > 8 {
            self.config.recent_queries.truncate(8);
        }
    }

    pub fn recall_recent_query(&mut self, idx: usize) -> bool {
        let Some(q) = self.config.recent_queries.get(idx).cloned() else {
            return false;
        };
        self.focus = FocusField::Query;
        self.set_query(q.clone());
        self.set_status(format!("Recalled history #{idx}: {q}"), false);
        true
    }

    pub fn clear_recent_queries(&mut self) {
        self.config.recent_queries.clear();
        self.set_status("Cleared recent query history", false);
    }

    pub fn select_hit_index(&mut self, idx: usize) -> bool {
        if idx >= self.hits.len() {
            return false;
        }
        self.selected = idx;
        self.ensure_selection_visible();
        if let Some(h) = self.hits.get(idx) {
            self.set_status(format!("Selected [{}] {}", h.badge, h.title), false);
        }
        true
    }

    pub fn rebuild_results(&mut self) {
        self.instant = calc::evaluate_instant(&self.query);

        let q = self.query.trim();
        let empty_q = q.is_empty();
        let mut hits: Vec<SearchHit> = Vec::new();

        // 1. Snippets & Workflows
        if matches!(self.scope, Scope::All | Scope::Snippets) {
            for s in &self.config.snippets {
                let m = if empty_q {
                    Some(fuzzy::FuzzyMatch {
                        score: if s.pinned { 240 } else { 90 },
                        matched_chars: Vec::new(),
                    })
                } else {
                    fuzzy::score_multi_field(q, &s.title, &s.alias, &s.content, &s.category)
                };
                if let Some(fm) = m {
                    let pin_boost = if s.pinned { 35 } else { 0 };
                    hits.push(SearchHit {
                        item: ResultRef::Snippet(s.id),
                        score: fm.score + pin_boost,
                        badge: if s.is_workflow { "FLOW" } else { "SNIP" },
                        title: s.title.clone(),
                        subtitle: single_line_preview(&s.content, 58),
                        right_tag: if s.alias.is_empty() {
                            s.category.clone()
                        } else {
                            format!(":{}", s.alias)
                        },
                        pinned: s.pinned,
                        matched_chars: fm.matched_chars,
                    });
                }
            }
        }

        // 2. Applications
        if matches!(self.scope, Scope::All | Scope::Apps) {
            for (idx, app) in self.apps.iter().enumerate() {
                let m = if empty_q {
                    let base = match app.source {
                        AppSource::Installed => 195,
                        AppSource::Builtin => 170 - (idx.min(12) as i32) * 3,
                        AppSource::SystemBin => 100,
                    };
                    Some(fuzzy::FuzzyMatch {
                        score: base,
                        matched_chars: Vec::new(),
                    })
                } else {
                    fuzzy::score_multi_field(q, &app.name, &app.id, &app.summary, &app.keywords)
                };
                if let Some(fm) = m {
                    hits.push(SearchHit {
                        item: ResultRef::App(idx),
                        score: fm.score + 10,
                        badge: "APP",
                        title: app.name.clone(),
                        subtitle: app.summary.clone(),
                        right_tag: format!("{} · {}", app.source.badge(), app.id),
                        pinned: false,
                        matched_chars: fm.matched_chars,
                    });
                }
            }
        }

        // 3. `/home` Files
        if matches!(self.scope, Scope::All | Scope::Files) {
            for (idx, f) in self.files.iter().enumerate() {
                let m = if empty_q {
                    Some(fuzzy::FuzzyMatch {
                        score: 85 - (idx.min(20) as i32),
                        matched_chars: Vec::new(),
                    })
                } else {
                    fuzzy::score_multi_field(q, &f.name, &f.ext, &f.path, "")
                };
                if let Some(fm) = m {
                    hits.push(SearchHit {
                        item: ResultRef::File(idx),
                        score: fm.score,
                        badge: if f.is_dir { "DIR" } else { "FILE" },
                        title: f.name.clone(),
                        subtitle: f.path.clone(),
                        right_tag: if f.is_dir {
                            String::from("Folder")
                        } else {
                            format_file_size(f.size)
                        },
                        pinned: false,
                        matched_chars: fm.matched_chars,
                    });
                }
            }
        }

        // 4. Built-in Instant Tools
        if matches!(self.scope, Scope::All | Scope::Tools) {
            for (idx, t) in self.tools.iter().enumerate() {
                let m = if empty_q {
                    let base = if self.scope == Scope::Tools {
                        180 - (idx as i32) * 2
                    } else {
                        65 - (idx as i32)
                    };
                    Some(fuzzy::FuzzyMatch {
                        score: base,
                        matched_chars: Vec::new(),
                    })
                } else {
                    fuzzy::score_multi_field(q, t.title, t.alias, t.subtitle, t.keywords)
                };
                if let Some(fm) = m {
                    hits.push(SearchHit {
                        item: ResultRef::Tool(idx),
                        score: fm.score,
                        badge: "TOOL",
                        title: String::from(t.title),
                        subtitle: String::from(t.subtitle),
                        right_tag: format!(":{}", t.alias),
                        pinned: false,
                        matched_chars: fm.matched_chars,
                    });
                }
            }
        }

        hits.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then(b.pinned.cmp(&a.pinned))
                .then(a.title.cmp(&b.title))
        });

        self.hits = hits;
        if self.hits.is_empty() {
            self.selected = 0;
            self.scroll = 0;
        } else {
            if self.selected >= self.hits.len() {
                self.selected = self.hits.len() - 1;
            }
            self.ensure_selection_visible();
        }
    }

    pub fn ensure_selection_visible(&mut self) {
        let cap = self.visible_rows_cap().max(1);
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + cap {
            self.scroll = self.selected + 1 - cap;
        }
    }

    pub fn move_selection(&mut self, delta: i32) {
        if self.hits.is_empty() {
            return;
        }
        let max_i = (self.hits.len() - 1) as i32;
        let next = (self.selected as i32 + delta).clamp(0, max_i) as usize;
        self.selected = next;
        self.ensure_selection_visible();
    }

    pub fn scroll_list(&mut self, delta: i32) {
        let cap = self.visible_rows_cap();
        let max_scroll = self.hits.len().saturating_sub(cap);
        if delta < 0 {
            self.scroll = self.scroll.saturating_sub((-delta) as usize);
        } else {
            self.scroll = (self.scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn selected_hit(&self) -> Option<&SearchHit> {
        self.hits.get(self.selected)
    }

    pub fn snippet_by_id(&self, id: u32) -> Option<&Snippet> {
        self.config.snippets.iter().find(|s| s.id == id)
    }

    // =======================================================================
    // Snippet CRUD (Add / Update / Pin / Delete)
    // =======================================================================

    pub fn load_selected_snippet_into_form(&mut self) -> bool {
        let Some(hit) = self.selected_hit().cloned() else {
            self.set_status("Select a snippet first to edit", true);
            return false;
        };
        if let ResultRef::Snippet(id) = hit.item {
            if let Some(s) = self.snippet_by_id(id).cloned() {
                self.editing_snippet_id = Some(s.id);
                self.form_title = s.title;
                self.form_alias = s.alias;
                self.form_category = s.category;
                self.form_body = s.content;
                self.form_is_workflow = s.is_workflow;
                self.form_pinned = s.pinned;
                self.focus = FocusField::SnippetTitle;
                self.set_status(format!("Editing snippet #{} — edit fields & click Save", s.id), false);
                return true;
            }
        }
        self.set_status("Selected item is not a snippet — use Composer to add one", true);
        false
    }

    pub fn reset_snippet_form(&mut self) {
        self.editing_snippet_id = None;
        self.form_title.clear();
        self.form_alias.clear();
        self.form_category = String::from("Custom");
        self.form_body.clear();
        self.form_is_workflow = true;
        self.form_pinned = false;
        self.set_status("Snippet composer cleared", false);
    }

    pub fn save_snippet_from_form(&mut self) -> Option<u32> {
        let title = self.form_title.trim().to_string();
        let body = self.form_body.trim().to_string();
        if title.is_empty() || body.is_empty() {
            self.set_status("Snippet Title and Content/Command are required", true);
            return None;
        }
        let alias = self
            .form_alias
            .trim()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        let category = if self.form_category.trim().is_empty() {
            String::from("Custom")
        } else {
            self.form_category.trim().to_string()
        };

        let saved_id = if let Some(eid) = self.editing_snippet_id {
            if let Some(slot) = self.config.snippets.iter_mut().find(|s| s.id == eid) {
                slot.title = title.clone();
                slot.alias = alias;
                slot.category = category;
                slot.content = body;
                slot.is_workflow = self.form_is_workflow;
                slot.pinned = self.form_pinned;
                eid
            } else {
                let nid = self.config.next_snippet_id();
                self.config.snippets.push(Snippet {
                    id: nid,
                    title: title.clone(),
                    alias,
                    category,
                    content: body,
                    is_workflow: self.form_is_workflow,
                    pinned: self.form_pinned,
                });
                nid
            }
        } else {
            let nid = self.config.next_snippet_id();
            self.config.snippets.push(Snippet {
                id: nid,
                title: title.clone(),
                alias,
                category,
                content: body,
                is_workflow: self.form_is_workflow,
                pinned: self.form_pinned,
            });
            nid
        };

        self.editing_snippet_id = None;
        self.form_title.clear();
        self.form_alias.clear();
        self.form_body.clear();
        self.form_pinned = false;
        self.rebuild_results();
        // Select the newly saved snippet if visible
        if let Some(pos) = self
            .hits
            .iter()
            .position(|h| h.item == ResultRef::Snippet(saved_id))
        {
            self.selected = pos;
            self.ensure_selection_visible();
        }
        self.set_status(format!("Saved snippet '{title}' (#{saved_id})"), false);
        Some(saved_id)
    }

    pub fn toggle_pin_selected_snippet(&mut self) -> bool {
        let Some(hit) = self.selected_hit().cloned() else {
            self.set_status("Select a snippet to pin or unpin", true);
            return false;
        };
        if let ResultRef::Snippet(id) = hit.item {
            if let Some(s) = self.config.snippets.iter_mut().find(|s| s.id == id) {
                s.pinned = !s.pinned;
                let now_pinned = s.pinned;
                let title = s.title.clone();
                self.rebuild_results();
                if let Some(pos) = self
                    .hits
                    .iter()
                    .position(|h| h.item == ResultRef::Snippet(id))
                {
                    self.selected = pos;
                    self.ensure_selection_visible();
                }
                self.set_status(
                    format!(
                        "{} snippet '{}'",
                        if now_pinned { "Pinned ★" } else { "Unpinned" },
                        title
                    ),
                    false,
                );
                return true;
            }
        }
        self.set_status("Only snippets/workflows can be pinned", true);
        false
    }

    pub fn delete_selected_snippet(&mut self) -> bool {
        let Some(hit) = self.selected_hit().cloned() else {
            self.set_status("Select a snippet to delete", true);
            return false;
        };
        if let ResultRef::Snippet(id) = hit.item {
            if let Some(pos) = self.config.snippets.iter().position(|s| s.id == id) {
                let removed = self.config.snippets.remove(pos);
                if self.editing_snippet_id == Some(id) {
                    self.editing_snippet_id = None;
                }
                self.rebuild_results();
                self.set_status(format!("Deleted snippet '{}'", removed.title), false);
                return true;
            }
        }
        self.set_status("Only custom/saved snippets can be deleted", true);
        false
    }

    // =======================================================================
    // Execution & Copy Actions
    // =======================================================================

    pub fn execute_primary(&mut self) -> ActionEffect {
        self.record_recent_query();
        // If instant calculation/unit/color/base is present AND no results or query is pure expression,
        // executing primary copies the instant answer right away!
        if let Some(inst) = self.instant.clone() {
            let val = inst.primary_copy_value();
            self.last_clipboard = val.clone();
            self.set_status(format!("Copied instant result: {val}"), false);
            return ActionEffect::CopyClipboard {
                text: val,
                label: String::from(inst.kind_badge()),
            };
        }
        self.execute_selected()
    }

    pub fn copy_primary(&mut self) -> ActionEffect {
        if let Some(inst) = self.instant.clone() {
            let val = inst.primary_copy_value();
            self.last_clipboard = val.clone();
            self.set_status(format!("Copied: {val}"), false);
            return ActionEffect::CopyClipboard {
                text: val,
                label: String::from(inst.kind_badge()),
            };
        }
        self.copy_selected(false)
    }

    pub fn copy_instant_secondary(&mut self) -> ActionEffect {
        if let Some(inst) = self.instant.clone() {
            let val = inst.secondary_copy_value();
            self.last_clipboard = val.clone();
            self.set_status(format!("Copied alt format: {val}"), false);
            return ActionEffect::CopyClipboard {
                text: val,
                label: String::from("Alt"),
            };
        }
        self.copy_selected(true)
    }

    pub fn execute_selected(&mut self) -> ActionEffect {
        let Some(hit) = self.selected_hit().cloned() else {
            if let Some(inst) = self.instant.clone() {
                let val = inst.primary_copy_value();
                self.last_clipboard = val.clone();
                self.set_status(format!("Copied: {val}"), false);
                return ActionEffect::CopyClipboard {
                    text: val,
                    label: String::from(inst.kind_badge()),
                };
            }
            self.set_status("No item selected to execute", true);
            return ActionEffect::None;
        };

        match hit.item {
            ResultRef::App(idx) => {
                if let Some(app) = self.apps.get(idx).cloned() {
                    self.set_status(format!("Launching {} ({})…", app.name, app.exec_path), false);
                    return ActionEffect::LaunchApp {
                        path: app.exec_path,
                        args: app.args,
                        cwd: app.cwd,
                        label: app.name,
                    };
                }
            }
            ResultRef::File(idx) => {
                if let Some(f) = self.files.get(idx).cloned() {
                    if f.is_dir {
                        self.set_status(format!("Opening folder {} in Files…", f.path), false);
                        return ActionEffect::LaunchApp {
                            path: String::from("/bin/explorer.elf"),
                            args: f.path.clone(),
                            cwd: f.path,
                            label: f.name,
                        };
                    }
                    let text_like = matches!(
                        f.ext.as_str(),
                        "txt" | "md" | "json" | "toml" | "rs" | "log" | "cfg" | "ini" | "csv" | "sh"
                    );
                    let launcher = if text_like {
                        "/bin/notepad.elf"
                    } else {
                        "/bin/explorer.elf"
                    };
                    self.set_status(format!("Opening {} via {launcher}…", f.path), false);
                    return ActionEffect::LaunchApp {
                        path: String::from(launcher),
                        args: f.path,
                        cwd: String::from("/home"),
                        label: f.name,
                    };
                }
            }
            ResultRef::Snippet(id) => {
                if let Some(s) = self.snippet_by_id(id).cloned() {
                    self.last_clipboard = s.content.clone();
                    self.set_status(
                        format!(
                            "Copied {} '{}' to clipboard",
                            if s.is_workflow { "workflow" } else { "snippet" },
                            s.title
                        ),
                        false,
                    );
                    return ActionEffect::CopyClipboard {
                        text: s.content,
                        label: s.title,
                    };
                }
            }
            ResultRef::Tool(idx) => {
                if let Some(tool) = self.tools.get(idx).cloned() {
                    return self.run_tool_action(tool.action);
                }
            }
        }
        ActionEffect::None
    }

    pub fn copy_selected(&mut self, secondary: bool) -> ActionEffect {
        let Some(hit) = self.selected_hit().cloned() else {
            return ActionEffect::None;
        };
        let (val, label) = match hit.item {
            ResultRef::App(idx) => {
                if let Some(a) = self.apps.get(idx) {
                    if secondary {
                        (a.id.clone(), a.name.clone())
                    } else {
                        (a.exec_path.clone(), a.name.clone())
                    }
                } else {
                    return ActionEffect::None;
                }
            }
            ResultRef::File(idx) => {
                if let Some(f) = self.files.get(idx) {
                    if secondary {
                        (f.name.clone(), f.name.clone())
                    } else {
                        (f.path.clone(), f.name.clone())
                    }
                } else {
                    return ActionEffect::None;
                }
            }
            ResultRef::Snippet(id) => {
                if let Some(s) = self.snippet_by_id(id) {
                    if secondary {
                        (format!(":{}", s.alias), s.title.clone())
                    } else {
                        (s.content.clone(), s.title.clone())
                    }
                } else {
                    return ActionEffect::None;
                }
            }
            ResultRef::Tool(idx) => {
                if let Some(t) = self.tools.get(idx) {
                    let txt = match t.action {
                        ToolAction::FillQuery(q) => String::from(q),
                        _ => String::from(t.title),
                    };
                    (txt, String::from(t.title))
                } else {
                    return ActionEffect::None;
                }
            }
        };
        self.last_clipboard = val.clone();
        self.set_status(format!("Copied '{}' -> {}", label, single_line_preview(&val, 44)), false);
        ActionEffect::CopyClipboard { text: val, label }
    }

    pub fn run_tool_action(&mut self, action: ToolAction) -> ActionEffect {
        match action {
            ToolAction::FillQuery(q) => {
                self.focus = FocusField::Query;
                self.set_query(q);
                self.set_status(format!("Evaluated quick command: {q}"), false);
                ActionEffect::None
            }
            ToolAction::RescanOs => ActionEffect::RescanOs,
            ToolAction::SaveConfig => ActionEffect::SaveConfig,
            ToolAction::LoadConfig => ActionEffect::LoadConfig,
            ToolAction::ExportJson => ActionEffect::ExportJson,
            ToolAction::ExportMarkdown => ActionEffect::ExportMarkdown,
            ToolAction::ToggleTheme => {
                self.config.theme = self.config.theme.toggle();
                let slug = self.config.theme.slug();
                self.set_status(format!("Theme switched -> {slug}"), false);
                ActionEffect::None
            }
        }
    }

    pub fn trigger_dock(&mut self, idx: usize) -> ActionEffect {
        let Some(item) = DOCK_ITEMS.get(idx).copied() else {
            return ActionEffect::None;
        };
        match item {
            DockItemKind::App {
                label,
                exec_path,
                args,
            } => {
                self.set_status(format!("Launching {label} ({exec_path})…"), false);
                ActionEffect::LaunchApp {
                    path: String::from(exec_path),
                    args: String::from(args),
                    cwd: String::from("/home"),
                    label: String::from(label),
                }
            }
            DockItemKind::SnippetAlias { label, alias } => {
                if let Some(s) = self
                    .config
                    .snippets
                    .iter()
                    .find(|s| s.alias.eq_ignore_ascii_case(alias))
                    .cloned()
                {
                    self.last_clipboard = s.content.clone();
                    self.set_status(format!("Copied pinned workflow '{label}': {}", s.content), false);
                    ActionEffect::CopyClipboard {
                        text: s.content,
                        label: s.title,
                    }
                } else {
                    self.set_query(alias);
                    self.set_status(format!("Filtered palette for :{alias}"), false);
                    ActionEffect::None
                }
            }
        }
    }

    // =======================================================================
    // Text Editing Helpers
    // =======================================================================

    pub fn insert_char(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        match self.focus {
            FocusField::Query => {
                if self.query.len() < 120 {
                    self.query.push(ch);
                    self.selected = 0;
                    self.scroll = 0;
                    self.rebuild_results();
                    return true;
                }
            }
            FocusField::SnippetTitle => {
                if self.form_title.len() < 64 {
                    self.form_title.push(ch);
                    return true;
                }
            }
            FocusField::SnippetAlias => {
                if self.form_alias.len() < 24 && !ch.is_whitespace() {
                    self.form_alias.push(ch.to_ascii_lowercase());
                    return true;
                }
            }
            FocusField::SnippetCategory => {
                if self.form_category.len() < 24 {
                    self.form_category.push(ch);
                    return true;
                }
            }
            FocusField::SnippetBody => {
                if self.form_body.len() < 256 {
                    self.form_body.push(ch);
                    return true;
                }
            }
        }
        false
    }

    pub fn backspace(&mut self) -> bool {
        match self.focus {
            FocusField::Query => {
                if self.query.pop().is_some() {
                    self.selected = 0;
                    self.scroll = 0;
                    self.rebuild_results();
                    return true;
                }
            }
            FocusField::SnippetTitle => return self.form_title.pop().is_some(),
            FocusField::SnippetAlias => return self.form_alias.pop().is_some(),
            FocusField::SnippetCategory => return self.form_category.pop().is_some(),
            FocusField::SnippetBody => return self.form_body.pop().is_some(),
        }
        false
    }

    // =======================================================================
    // Pointer Hit Testing (exact parity with `ui.rs` & `semantic.rs`)
    // =======================================================================

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        for i in 0..Scope::ALL_SCOPES.len() {
            if Layout::scope_tab_rect(i).contains_point(x, y) {
                return Some(HitTarget::ScopeTab(i));
            }
        }
        for (i, btn) in UtilityBtn::ALL.iter().copied().enumerate() {
            if Layout::utility_btn_rect(i).contains_point(x, y) {
                return Some(HitTarget::Utility(btn));
            }
        }
        if Layout::query_input_rect().contains_point(x, y) {
            return Some(HitTarget::QueryInput);
        }
        if Layout::clear_query_rect().contains_point(x, y) {
            return Some(HitTarget::ClearQuery);
        }
        if Layout::run_primary_rect().contains_point(x, y) {
            return Some(HitTarget::RunPrimary);
        }
        if Layout::copy_primary_rect().contains_point(x, y) {
            return Some(HitTarget::CopyPrimary);
        }
        for i in 0..QUICK_CHIPS.len() {
            if Layout::quick_chip_rect(i).contains_point(x, y) {
                return Some(HitTarget::QuickChip(i));
            }
        }

        let has_instant = self.instant.is_some();
        if has_instant {
            if Layout::instant_copy_primary_rect().contains_point(x, y) {
                return Some(HitTarget::InstantCopyPrimary);
            }
            if Layout::instant_copy_alt_rect().contains_point(x, y) {
                return Some(HitTarget::InstantCopyAlt);
            }
        }
        if Layout::scroll_up_rect(has_instant).contains_point(x, y) {
            return Some(HitTarget::ScrollUp);
        }
        if Layout::scroll_down_rect(has_instant).contains_point(x, y) {
            return Some(HitTarget::ScrollDown);
        }
        let vis_cap = self.visible_rows_cap();
        let vis_count = self.hits.len().saturating_sub(self.scroll).min(vis_cap);
        for vi in 0..vis_count {
            if Layout::result_row_rect(vi, has_instant).contains_point(x, y) {
                return Some(HitTarget::ResultRow(vi));
            }
        }

        for (i, btn) in InspectorBtn::ALL.iter().copied().enumerate() {
            if Layout::inspector_btn_rect(i).contains_point(x, y) {
                return Some(HitTarget::Inspector(btn));
            }
        }
        if Layout::snip_title_rect().contains_point(x, y) {
            return Some(HitTarget::SnipTitleInput);
        }
        if Layout::snip_alias_rect().contains_point(x, y) {
            return Some(HitTarget::SnipAliasInput);
        }
        if Layout::snip_cat_rect().contains_point(x, y) {
            return Some(HitTarget::SnipCatInput);
        }
        if Layout::snip_body_rect().contains_point(x, y) {
            return Some(HitTarget::SnipBodyInput);
        }
        if Layout::snip_workflow_chk_rect().contains_point(x, y) {
            return Some(HitTarget::SnipWorkflowChk);
        }
        if Layout::snip_pinned_chk_rect().contains_point(x, y) {
            return Some(HitTarget::SnipPinnedChk);
        }
        if Layout::snip_save_btn_rect().contains_point(x, y) {
            return Some(HitTarget::SnipSaveBtn);
        }
        if Layout::snip_reset_btn_rect().contains_point(x, y) {
            return Some(HitTarget::SnipResetBtn);
        }
        for i in 0..DOCK_COUNT {
            if Layout::dock_btn_rect(i).contains_point(x, y) {
                return Some(HitTarget::DockBtn(i));
            }
        }
        None
    }

    pub fn handle_click(&mut self, target: HitTarget) -> ActionEffect {
        match target {
            HitTarget::ScopeTab(i) => {
                if let Some(&sc) = Scope::ALL_SCOPES.get(i) {
                    self.set_scope(sc);
                }
                ActionEffect::None
            }
            HitTarget::Utility(btn) => match btn {
                UtilityBtn::Rescan => ActionEffect::RescanOs,
                UtilityBtn::Save => ActionEffect::SaveConfig,
                UtilityBtn::Load => ActionEffect::LoadConfig,
                UtilityBtn::ExportJson => ActionEffect::ExportJson,
                UtilityBtn::ExportMd => ActionEffect::ExportMarkdown,
                UtilityBtn::Theme => self.run_tool_action(ToolAction::ToggleTheme),
            },
            HitTarget::QueryInput => {
                self.focus = FocusField::Query;
                ActionEffect::None
            }
            HitTarget::ClearQuery => {
                self.focus = FocusField::Query;
                self.set_query("");
                self.set_status("Search cleared", false);
                ActionEffect::None
            }
            HitTarget::RunPrimary => self.execute_primary(),
            HitTarget::CopyPrimary => self.copy_primary(),
            HitTarget::QuickChip(i) => {
                if let Some(&(_, expr)) = QUICK_CHIPS.get(i) {
                    self.focus = FocusField::Query;
                    self.set_query(expr);
                    self.set_status(format!("Instant query -> {expr}"), false);
                }
                ActionEffect::None
            }
            HitTarget::InstantCopyPrimary => self.copy_primary(),
            HitTarget::InstantCopyAlt => self.copy_instant_secondary(),
            HitTarget::ScrollUp => {
                self.scroll_list(-2);
                ActionEffect::None
            }
            HitTarget::ScrollDown => {
                self.scroll_list(2);
                ActionEffect::None
            }
            HitTarget::ResultRow(vi) => {
                let idx = self.scroll + vi;
                if idx < self.hits.len() {
                    if self.selected == idx {
                        // Clicking the already-selected row runs/copies it for speedy UX
                        return self.execute_selected();
                    }
                    self.selected = idx;
                    if let Some(h) = self.hits.get(idx) {
                        self.set_status(format!("Selected [{}] {}", h.badge, h.title), false);
                    }
                }
                ActionEffect::None
            }
            HitTarget::Inspector(btn) => match btn {
                InspectorBtn::Exec => self.execute_selected(),
                InspectorBtn::CopyPrimary => self.copy_selected(false),
                InspectorBtn::CopyAlt => self.copy_selected(true),
                InspectorBtn::PinToggle => {
                    self.toggle_pin_selected_snippet();
                    ActionEffect::None
                }
                InspectorBtn::EditSnippet => {
                    self.load_selected_snippet_into_form();
                    ActionEffect::None
                }
                InspectorBtn::DeleteSnippet => {
                    self.delete_selected_snippet();
                    ActionEffect::None
                }
            },
            HitTarget::SnipTitleInput => {
                self.focus = FocusField::SnippetTitle;
                ActionEffect::None
            }
            HitTarget::SnipAliasInput => {
                self.focus = FocusField::SnippetAlias;
                ActionEffect::None
            }
            HitTarget::SnipCatInput => {
                self.focus = FocusField::SnippetCategory;
                ActionEffect::None
            }
            HitTarget::SnipBodyInput => {
                self.focus = FocusField::SnippetBody;
                ActionEffect::None
            }
            HitTarget::SnipWorkflowChk => {
                self.form_is_workflow = !self.form_is_workflow;
                ActionEffect::None
            }
            HitTarget::SnipPinnedChk => {
                self.form_pinned = !self.form_pinned;
                ActionEffect::None
            }
            HitTarget::SnipSaveBtn => {
                if self.save_snippet_from_form().is_some() {
                    ActionEffect::SaveConfig
                } else {
                    ActionEffect::None
                }
            }
            HitTarget::SnipResetBtn => {
                self.reset_snippet_form();
                ActionEffect::None
            }
            HitTarget::DockBtn(i) => self.trigger_dock(i),
        }
    }

    pub fn scope_count(&self, scope: Scope) -> usize {
        match scope {
            Scope::All => {
                self.apps.len() + self.files.len() + self.config.snippets.len() + self.tools.len()
            }
            Scope::Apps => self.apps.len(),
            Scope::Files => self.files.len(),
            Scope::Snippets => self.config.snippets.len(),
            Scope::Tools => self.tools.len(),
        }
    }

    pub fn theme(&self) -> ThemeMode {
        self.config.theme
    }
}

pub fn single_line_preview(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        let mapped = match ch {
            '\n' | '\r' | '\t' => ' ',
            c => c,
        };
        if out.chars().count() >= max_chars {
            out.push('…');
            break;
        }
        out.push(mapped);
    }
    out
}

pub fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        let kb10 = (bytes * 10) / 1024;
        format!("{}.{} KB", kb10 / 10, kb10 % 10)
    } else {
        let mb10 = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MB", mb10 / 10, mb10 % 10)
    }
}
