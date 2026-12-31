//! Pure SnipBox domain engine: snippet store, `{{variable=default}}` template
//! parser & live expander, search/filter/sort, editor state, and persistence codec.
//! Compiles cleanly on both macOS host (`cargo test`) and `x86_64-unknown-none` (`no_std`).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Ai,
    Shell,
    Email,
    Code,
}

impl Category {
    pub const ALL: [Category; 4] = [
        Category::Ai,
        Category::Shell,
        Category::Email,
        Category::Code,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ai => "AI",
            Self::Shell => "Shell",
            Self::Email => "Email",
            Self::Code => "Code",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Ai => "ai",
            Self::Shell => "shell",
            Self::Email => "email",
            Self::Code => "code",
        }
    }

    pub fn from_key(s: &str) -> Self {
        Self::from_name(s).unwrap_or(Self::Ai)
    }

    pub fn from_name(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("ai") {
            Some(Self::Ai)
        } else if t.eq_ignore_ascii_case("shell") || t.eq_ignore_ascii_case("cli") {
            Some(Self::Shell)
        } else if t.eq_ignore_ascii_case("email") || t.eq_ignore_ascii_case("mail") {
            Some(Self::Email)
        } else if t.eq_ignore_ascii_case("code") || t.eq_ignore_ascii_case("dev") {
            Some(Self::Code)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterCategory {
    All,
    Ai,
    Shell,
    Email,
    Code,
    Favorites,
}

impl FilterCategory {
    pub const TABS: [FilterCategory; 6] = [
        FilterCategory::All,
        FilterCategory::Ai,
        FilterCategory::Shell,
        FilterCategory::Email,
        FilterCategory::Code,
        FilterCategory::Favorites,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Ai => "AI",
            Self::Shell => "Shell",
            Self::Email => "Email",
            Self::Code => "Code",
            Self::Favorites => "Pinned",
        }
    }

    pub fn matches(self, snip: &Snippet) -> bool {
        match self {
            Self::All => true,
            Self::Ai => snip.category == Category::Ai,
            Self::Shell => snip.category == Category::Shell,
            Self::Email => snip.category == Category::Email,
            Self::Code => snip.category == Category::Code,
            Self::Favorites => snip.favorite,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("all") {
            Some(Self::All)
        } else if t.eq_ignore_ascii_case("ai") {
            Some(Self::Ai)
        } else if t.eq_ignore_ascii_case("shell") {
            Some(Self::Shell)
        } else if t.eq_ignore_ascii_case("email") {
            Some(Self::Email)
        } else if t.eq_ignore_ascii_case("code") {
            Some(Self::Code)
        } else if t.eq_ignore_ascii_case("pinned")
            || t.eq_ignore_ascii_case("favorites")
            || t.eq_ignore_ascii_case("fav")
        {
            Some(Self::Favorites)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    Usage,
    Alpha,
    Pinned,
}

impl SortMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Usage => "Top Used",
            Self::Alpha => "A-Z",
            Self::Pinned => "Pinned",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::Usage => Self::Pinned,
            Self::Pinned => Self::Alpha,
            Self::Alpha => Self::Usage,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Self::Usage => Self::Alpha,
            Self::Pinned => Self::Usage,
            Self::Alpha => Self::Pinned,
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("usage") || t.eq_ignore_ascii_case("top") || t.eq_ignore_ascii_case("used") {
            Some(Self::Usage)
        } else if t.eq_ignore_ascii_case("pinned") || t.eq_ignore_ascii_case("favorites") || t.eq_ignore_ascii_case("fav") {
            Some(Self::Pinned)
        } else if t.eq_ignore_ascii_case("alpha") || t.eq_ignore_ascii_case("az") || t.eq_ignore_ascii_case("a-z") {
            Some(Self::Alpha)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    pub id: u32,
    pub title: String,
    pub trigger: String,
    pub category: Category,
    pub tags: Vec<String>,
    pub body: String,
    pub favorite: bool,
    pub use_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VarSpec {
    pub name: String,
    pub default_val: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateSegment {
    Literal(String),
    Variable {
        name: String,
        default_val: String,
        raw: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpandedSegment {
    Literal(String),
    Substituted {
        name: String,
        value: String,
        is_placeholder: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    None,
    Search,
    VarInput(usize),
    EditTitle,
    EditTrigger,
    EditTags,
    EditBody,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorDraft {
    pub editing_id: Option<u32>,
    pub title: String,
    pub trigger: String,
    pub category: Category,
    pub tags_text: String,
    pub body: String,
    pub favorite: bool,
}

#[derive(Debug, Clone)]
pub struct TextStats {
    pub chars: usize,
    pub words: usize,
    pub lines: usize,
    pub vars_filled: usize,
    pub vars_total: usize,
}

pub struct AppState {
    pub snippets: Vec<Snippet>,
    pub next_id: u32,
    pub filter: FilterCategory,
    pub sort: SortMode,
    pub search: String,
    pub selected_id: u32,
    pub list_scroll: usize,
    pub var_specs: Vec<VarSpec>,
    pub var_values: Vec<String>,
    pub var_pristine: Vec<bool>,
    pub focus: FocusTarget,
    pub editor: Option<EditorDraft>,
    pub status: String,
    pub status_kind: StatusKind,
    pub last_copied_len: usize,
    pub dirty: bool,
    pub sem_log: SemanticLogger,
}

/// Parses a snippet body into literal runs and `{{name}}` / `{{name=default}}` tokens.
/// Never panics on malformed braces, empty tokens, or arbitrary UTF-8 input.
pub fn parse_template(body: &str) -> Vec<TemplateSegment> {
    let mut segments = Vec::new();
    let mut lit_buf = String::new();
    let bytes = body.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'{' && bytes[i + 1] == b'{' {
            if let Some(rel_end) = body[i + 2..].find("}}") {
                let inner = &body[i + 2..i + 2 + rel_end];
                // Do not span newlines inside a variable token.
                if !inner.contains('\n') && !inner.contains('\r') && !inner.contains("{{") {
                    let (raw_name, raw_default) = match inner.find('=') {
                        Some(eq) => (&inner[..eq], &inner[eq + 1..]),
                        None => (inner, ""),
                    };
                    let name = raw_name.trim();
                    if is_valid_var_name(name) {
                        if !lit_buf.is_empty() {
                            segments.push(TemplateSegment::Literal(core::mem::take(&mut lit_buf)));
                        }
                        let raw = body[i..i + 4 + rel_end].to_string();
                        segments.push(TemplateSegment::Variable {
                            name: name.to_string(),
                            default_val: raw_default.trim().to_string(),
                            raw,
                        });
                        i = i + 4 + rel_end;
                        continue;
                    }
                }
            }
        }
        // Advance by one full UTF-8 char.
        if let Some(ch) = body[i..].chars().next() {
            lit_buf.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    if !lit_buf.is_empty() {
        segments.push(TemplateSegment::Literal(lit_buf));
    }
    segments
}

fn is_valid_var_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 40 {
        return false;
    }
    name.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
}

/// Extracts unique `{{variable}}` specs in order of first appearance.
pub fn extract_variables(body: &str) -> Vec<VarSpec> {
    let mut vars: Vec<VarSpec> = Vec::new();
    for seg in parse_template(body) {
        if let TemplateSegment::Variable {
            name, default_val, ..
        } = seg
        {
            if let Some(existing) = vars.iter_mut().find(|v| v.name == name) {
                if existing.default_val.is_empty() && !default_val.is_empty() {
                    existing.default_val = default_val;
                }
            } else {
                vars.push(VarSpec { name, default_val });
            }
        }
    }
    vars
}

/// Expands a template using current variable values (matching by variable name) and an optional
/// clipboard string for `{{clip}}`.
pub fn expand_template(
    body: &str,
    values: &[(String, String)],
    clipboard_text: Option<&str>,
) -> (String, Vec<ExpandedSegment>) {
    let segments = parse_template(body);
    let mut out = String::new();
    let mut expanded = Vec::with_capacity(segments.len());

    for seg in segments {
        match seg {
            TemplateSegment::Literal(lit) => {
                out.push_str(&lit);
                expanded.push(ExpandedSegment::Literal(lit));
            }
            TemplateSegment::Variable {
                name,
                default_val,
                raw,
            } => {
                let explicit = values
                    .iter()
                    .find(|(k, _)| k == &name)
                    .map(|(_, v)| v.as_str())
                    .unwrap_or("");
                let (val, is_placeholder) = if !explicit.is_empty() {
                    (explicit.to_string(), false)
                } else if name == "clip" {
                    match clipboard_text.filter(|c| !c.is_empty()) {
                        Some(c) => (c.to_string(), false),
                        None => (
                            if !default_val.is_empty() {
                                default_val
                            } else {
                                raw
                            },
                            true,
                        ),
                    }
                } else if !default_val.is_empty() {
                    (default_val, false)
                } else {
                    (raw, true)
                };
                out.push_str(&val);
                expanded.push(ExpandedSegment::Substituted {
                    name,
                    value: val,
                    is_placeholder,
                });
            }
        }
    }
    (out, expanded)
}

pub fn compute_text_stats(text: &str, vars_filled: usize, vars_total: usize) -> TextStats {
    let chars = text.chars().count();
    let words = text.split_whitespace().count();
    let lines = if text.is_empty() {
        0
    } else {
        text.lines().count().max(1)
    };
    TextStats {
        chars,
        words,
        lines,
        vars_filled,
        vars_total,
    }
}

pub fn normalize_trigger(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::from(":snip");
    }
    let clean: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_' | '/' | '.'))
        .collect();
    if clean.is_empty() {
        String::from(":snip")
    } else if clean.starts_with(':') || clean.starts_with('/') {
        clean.to_ascii_lowercase()
    } else {
        format!(":{}", clean.to_ascii_lowercase())
    }
}

pub fn parse_tags(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(|c: char| c == ',' || c == ' ' || c == '#') {
        let t = part.trim().to_ascii_lowercase();
        if !t.is_empty() && t.len() <= 20 && !out.contains(&t) {
            out.push(t);
            if out.len() >= 6 {
                break;
            }
        }
    }
    out
}

pub fn default_snippets() -> Vec<Snippet> {
    vec![
        Snippet {
            id: 1,
            title: String::from("AI Code Review Prompt"),
            trigger: String::from(":review"),
            category: Category::Ai,
            tags: vec![String::from("ai"), String::from("review"), String::from("rust")],
            body: String::from(
                "Review this {{language=Rust}} implementation focusing on {{focus=safety and edge cases}}.\n\
                 Prioritize critical bugs first, then suggest clean refactors.\n\
                 Keep feedback {{tone=concise}} with minimal diff examples.",
            ),
            favorite: true,
            use_count: 18,
        },
        Snippet {
            id: 2,
            title: String::from("Docker Compose Logs"),
            trigger: String::from(":docker"),
            category: Category::Shell,
            tags: vec![String::from("docker"), String::from("ops"), String::from("logs")],
            body: String::from(
                "docker compose -f compose.{{env=staging}}.yml ps {{service=api-gateway}} && \\\n\
                 docker compose -f compose.{{env=staging}}.yml logs --tail={{lines=120}} -f {{service=api-gateway}}",
            ),
            favorite: true,
            use_count: 14,
        },
        Snippet {
            id: 3,
            title: String::from("Client Follow-Up Email"),
            trigger: String::from(":followup"),
            category: Category::Email,
            tags: vec![String::from("email"), String::from("client"), String::from("sync")],
            body: String::from(
                "Hi {{recipient=Alex}},\n\n\
                 Following up on {{topic=Q3 architecture milestones}} from our call.\n\
                 Could you confirm we are aligned before {{deadline=Friday 3pm}}?\n\n\
                 Best regards,",
            ),
            favorite: true,
            use_count: 11,
        },
        Snippet {
            id: 4,
            title: String::from("Git Rebase & Safe Push"),
            trigger: String::from(":gitfix"),
            category: Category::Shell,
            tags: vec![String::from("git"), String::from("cli"), String::from("rebase")],
            body: String::from(
                "git fetch origin && git rebase -i HEAD~{{commits=3}} && \\\n\
                 git push --force-with-lease origin {{branch=feat/snipbox}}",
            ),
            favorite: false,
            use_count: 12,
        },
        Snippet {
            id: 5,
            title: String::from("Daily Standup Status"),
            trigger: String::from(":standup"),
            category: Category::Email,
            tags: vec![String::from("team"), String::from("agile"), String::from("daily")],
            body: String::from(
                "Daily Standup ({{team=Platform}}):\n\
                 - Yesterday: {{yesterday=finished variable parser}}\n\
                 - Today: {{today=clipboard sync and UI polish}}\n\
                 - Blockers: {{blockers=none}}",
            ),
            favorite: false,
            use_count: 10,
        },
        Snippet {
            id: 6,
            title: String::from("Rust Unit Test Boilerplate"),
            trigger: String::from(":rtest"),
            category: Category::Code,
            tags: vec![String::from("rust"), String::from("test"), String::from("tdd")],
            body: String::from(
                "#[test]\n\
                 fn {{module=engine}}_{{scenario=expands_vars}}() {\n\
                     let got = {{module=engine}}::run(\"{{input=sample}}\");\n\
                     assert_eq!(got, {{expected=Ok(1)}});\n\
                 }",
            ),
            favorite: false,
            use_count: 9,
        },
        Snippet {
            id: 7,
            title: String::from("SQL Query Optimizer"),
            trigger: String::from(":sqlopt"),
            category: Category::Ai,
            tags: vec![String::from("ai"), String::from("sql"), String::from("perf")],
            body: String::from(
                "Analyze this {{engine=PostgreSQL 16}} query on `{{table=orders}}`.\n\
                 Target p95 latency under {{target=40ms}}. Recommend composite indexes\n\
                 and explain the EXPLAIN ANALYZE plan changes.",
            ),
            favorite: false,
            use_count: 8,
        },
        Snippet {
            id: 8,
            title: String::from("GitHub PR Description"),
            trigger: String::from(":prdesc"),
            category: Category::Code,
            tags: vec![String::from("git"), String::from("pr"), String::from("docs")],
            body: String::from(
                "## Summary\n\
                 {{summary=Implement live variable substitution}} (Closes #{{issue=142}})\n\n\
                 ## Verification\n\
                 - Verified via {{checks=cargo test and QEMU GUI}}",
            ),
            favorite: true,
            use_count: 7,
        },
        Snippet {
            id: 9,
            title: String::from("SSH Local Port Tunnel"),
            trigger: String::from(":sshtun"),
            category: Category::Shell,
            tags: vec![String::from("ssh"), String::from("network"), String::from("ops")],
            body: String::from(
                "ssh -N -L {{local_port=5432}}:{{remote_host=db.internal}}:{{remote_port=5432}} {{bastion=ops@bastion.lan}}",
            ),
            favorite: false,
            use_count: 6,
        },
        Snippet {
            id: 10,
            title: String::from("Bug Triage Assistant"),
            trigger: String::from(":bugrep"),
            category: Category::Ai,
            tags: vec![String::from("ai"), String::from("debug"), String::from("triage")],
            body: String::from(
                "Diagnose root cause in `{{component=clipboard}}` where {{symptom=truncates long text}}.\n\
                 List 3 ranked hypotheses, a minimal reproducer, and a safe patch.\n\
                 Context snippet: {{clip=paste error log here}}",
            ),
            favorite: false,
            use_count: 5,
        },
    ]
}

impl AppState {
    pub fn new(loaded: Option<Vec<Snippet>>) -> Self {
        let mut sem_log = SemanticLogger::new("snipbox");
        let (snippets, status, source) = match loaded {
            Some(list) if !list.is_empty() => {
                let count = list.len();
                sem_log.log_file(
                    0,
                    LogActor::App,
                    "snippets.load",
                    "/home/.appdata/snipbox/snippets.dat",
                    &format!("{} snippets", count),
                );
                (
                    list,
                    format!(
                        "Loaded {} snippets from /home/.appdata/snipbox/snippets.dat",
                        count
                    ),
                    "saved",
                )
            }
            _ => {
                let defaults = default_snippets();
                let count = defaults.len();
                (
                    defaults,
                    format!(
                        "Ready with {} starter snippets · Click a snippet or type variables to expand live",
                        count
                    ),
                    "defaults",
                )
            }
        };
        let next_id = snippets.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        let selected_id = snippets.first().map(|s| s.id).unwrap_or(0);
        let snippet_count = snippets.len();
        sem_log.record(
            0,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "snipbox",
            &format!("source={} count={}", source, snippet_count),
        );
        let mut st = Self {
            snippets,
            next_id,
            filter: FilterCategory::All,
            sort: SortMode::Usage,
            search: String::new(),
            selected_id,
            list_scroll: 0,
            var_specs: Vec::new(),
            var_values: Vec::new(),
            var_pristine: Vec::new(),
            focus: FocusTarget::None,
            editor: None,
            status,
            status_kind: StatusKind::Info,
            last_copied_len: 0,
            dirty: false,
            sem_log,
        };
        // Ensure selection matches first visible item under initial sort.
        let visible = st.filtered_ids();
        if let Some(&first_id) = visible.first() {
            st.select_snippet(first_id, false);
        }
        st
    }

    pub fn set_status(&mut self, kind: StatusKind, msg: String) {
        self.status_kind = kind;
        self.status = msg;
    }

    pub fn count_for_filter(&self, filter: FilterCategory) -> usize {
        self.snippets.iter().filter(|s| filter.matches(s)).count()
    }

    /// Returns matching snippet IDs ordered by exact-trigger priority, then active `SortMode`.
    pub fn filtered_ids(&self) -> Vec<u32> {
        let q = self.search.trim().to_ascii_lowercase();
        let mut matches: Vec<(u8, &Snippet)> = Vec::new();

        for snip in &self.snippets {
            if !self.filter.matches(snip) {
                continue;
            }
            if q.is_empty() {
                matches.push((2, snip));
                continue;
            }
            let trig_low = snip.trigger.to_ascii_lowercase();
            let trig_bare = trig_low.trim_start_matches(':');
            let q_bare = q.trim_start_matches(':');
            if trig_low == q || (!q_bare.is_empty() && trig_bare == q_bare) {
                matches.push((0, snip));
            } else if trig_low.contains(&q)
                || snip.title.to_ascii_lowercase().contains(&q)
                || snip.tags.iter().any(|t| t.to_ascii_lowercase().contains(&q))
                || snip.body.to_ascii_lowercase().contains(&q)
            {
                matches.push((1, snip));
            }
        }

        matches.sort_by(|(ra, a), (rb, b)| {
            ra.cmp(rb).then_with(|| match self.sort {
                SortMode::Usage => b
                    .use_count
                    .cmp(&a.use_count)
                    .then_with(|| a.title.to_ascii_lowercase().cmp(&b.title.to_ascii_lowercase())),
                SortMode::Pinned => b
                    .favorite
                    .cmp(&a.favorite)
                    .then_with(|| b.use_count.cmp(&a.use_count))
                    .then_with(|| a.id.cmp(&b.id)),
                SortMode::Alpha => a
                    .title
                    .to_ascii_lowercase()
                    .cmp(&b.title.to_ascii_lowercase())
                    .then_with(|| a.id.cmp(&b.id)),
            })
        });

        matches.into_iter().map(|(_, s)| s.id).collect()
    }

    pub fn selected_snippet(&self) -> Option<&Snippet> {
        self.snippets.iter().find(|s| s.id == self.selected_id)
    }

    pub fn selected_snippet_mut(&mut self) -> Option<&mut Snippet> {
        let id = self.selected_id;
        self.snippets.iter_mut().find(|s| s.id == id)
    }

    /// Selects a snippet, syncs its `{{variables}}` with default values, and optionally focuses
    /// the first variable field (in pristine/replace-on-type state) for rapid keyboard entry.
    pub fn select_snippet(&mut self, id: u32, focus_first_var: bool) {
        self.selected_id = id;
        self.editor = None;
        self.sync_variables_from_selected();
        if focus_first_var && !self.var_specs.is_empty() {
            self.focus = FocusTarget::VarInput(0);
        } else if matches!(self.focus, FocusTarget::VarInput(_)) {
            self.focus = if self.var_specs.is_empty() {
                FocusTarget::None
            } else {
                FocusTarget::VarInput(0)
            };
        }
        if let Some(snip) = self.selected_snippet() {
            let title = snip.title.clone();
            let trig = snip.trigger.clone();
            let nvars = self.var_specs.len();
            self.set_status(
                StatusKind::Info,
                format!("Selected '{}' ({}) · {} variables ready", title, trig, nvars),
            );
        }
    }

    pub fn sync_variables_from_selected(&mut self) {
        let body = self
            .selected_snippet()
            .map(|s| s.body.clone())
            .unwrap_or_default();
        self.var_specs = extract_variables(&body);
        self.var_values = self
            .var_specs
            .iter()
            .map(|v| v.default_val.clone())
            .collect();
        self.var_pristine = self.var_specs.iter().map(|_| true).collect();
    }

    pub fn reset_variables(&mut self) {
        for (i, spec) in self.var_specs.iter().enumerate() {
            if let Some(val) = self.var_values.get_mut(i) {
                *val = spec.default_val.clone();
            }
            if let Some(p) = self.var_pristine.get_mut(i) {
                *p = true;
            }
        }
        self.set_status(
            StatusKind::Info,
            String::from("Reset all {{variables}} back to template defaults"),
        );
    }

    pub fn variable_pairs(&self) -> Vec<(String, String)> {
        self.var_specs
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let val = self.var_values.get(i).cloned().unwrap_or_default();
                (spec.name.clone(), val)
            })
            .collect()
    }

    pub fn expand_selected(&self, clipboard_text: Option<&str>) -> (String, Vec<ExpandedSegment>, TextStats) {
        let Some(snip) = self.selected_snippet() else {
            return (
                String::new(),
                Vec::new(),
                compute_text_stats("", 0, 0),
            );
        };
        let pairs = self.variable_pairs();
        let (text, segs) = expand_template(&snip.body, &pairs, clipboard_text);
        let filled = self
            .var_values
            .iter()
            .filter(|v| !v.trim().is_empty())
            .count();
        let stats = compute_text_stats(&text, filled, self.var_specs.len());
        (text, segs, stats)
    }

    pub fn record_copy(&mut self, expanded_len: usize, raw_mode: bool) {
        let title = if let Some(s) = self.selected_snippet_mut() {
            s.use_count = s.use_count.saturating_add(1);
            s.title.clone()
        } else {
            String::from("Snippet")
        };
        self.last_copied_len = expanded_len;
        self.dirty = true;
        let kind_str = if raw_mode { "raw template" } else { "expanded snippet" };
        self.set_status(
            StatusKind::Success,
            format!(
                "Copied {} '{}' ({} chars) to FreeModOS clipboard",
                kind_str, title, expanded_len
            ),
        );
    }

    pub fn set_filter(&mut self, filter: FilterCategory) {
        self.filter = filter;
        self.list_scroll = 0;
        self.ensure_valid_selection();
        let count = self.filtered_ids().len();
        self.set_status(
            StatusKind::Info,
            format!("Filter: {} ({} snippets)", filter.label(), count),
        );
    }

    pub fn cycle_sort(&mut self) {
        self.sort = self.sort.next();
        self.list_scroll = 0;
        self.set_status(
            StatusKind::Info,
            format!("Sorted snippets by: {}", self.sort.label()),
        );
    }

    pub fn set_sort(&mut self, sort: SortMode) {
        self.sort = sort;
        self.list_scroll = 0;
        self.set_status(
            StatusKind::Info,
            format!("Sorted snippets by: {}", self.sort.label()),
        );
    }

    pub fn ensure_valid_selection(&mut self) {
        let ids = self.filtered_ids();
        if ids.is_empty() {
            return;
        }
        if !ids.contains(&self.selected_id) {
            self.select_snippet(ids[0], false);
        }
        if self.list_scroll >= ids.len() {
            self.list_scroll = 0;
        }
    }

    pub fn step_selection(&mut self, delta: i32, page_size: usize) {
        let ids = self.filtered_ids();
        if ids.is_empty() {
            return;
        }
        let cur_idx = ids.iter().position(|&id| id == self.selected_id).unwrap_or(0);
        let next_idx = if delta < 0 {
            cur_idx.saturating_sub(delta.unsigned_abs() as usize)
        } else {
            (cur_idx + delta as usize).min(ids.len() - 1)
        };
        if next_idx < self.list_scroll {
            self.list_scroll = next_idx;
        } else if page_size > 0 && next_idx >= self.list_scroll + page_size {
            self.list_scroll = next_idx + 1 - page_size;
        }
        self.select_snippet(ids[next_idx], true);
    }

    pub fn scroll_list(&mut self, delta: i32, page_size: usize) -> bool {
        let total = self.filtered_ids().len();
        let max_scroll = total.saturating_sub(page_size);
        let prev = self.list_scroll;
        if delta < 0 {
            self.list_scroll = self.list_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.list_scroll = (self.list_scroll + delta as usize).min(max_scroll);
        }
        if self.list_scroll != prev {
            let start = self.list_scroll + 1;
            let end = (self.list_scroll + page_size).min(total);
            self.set_status(
                StatusKind::Info,
                format!("Showing snippets {}-{} of {}", start, end, total),
            );
            true
        } else {
            false
        }
    }

    pub fn set_search(&mut self, query: &str) {
        let clean: String = query
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect();
        self.search = clean;
        self.list_scroll = 0;
        self.ensure_valid_selection();
        self.focus = FocusTarget::Search;
        if self.search.is_empty() {
            self.set_status(StatusKind::Info, String::from("Cleared search filter"));
        } else {
            let hits = self.filtered_ids().len();
            self.set_status(
                StatusKind::Info,
                format!("Search '{}' -> {} match(es)", self.search, hits),
            );
        }
    }

    pub fn set_var_value(&mut self, idx: usize, value: &str) -> bool {
        if idx >= self.var_values.len() {
            return false;
        }
        let clean: String = value
            .chars()
            .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
            .filter(|c| !c.is_control())
            .take(96)
            .collect();
        self.var_values[idx] = clean.clone();
        if let Some(p) = self.var_pristine.get_mut(idx) {
            *p = false;
        }
        self.focus = FocusTarget::VarInput(idx);
        if let Some(spec) = self.var_specs.get(idx) {
            let name = spec.name.clone();
            self.set_status(
                StatusKind::Info,
                format!("Live preview updated: {{{{{}}}}} = \"{}\"", name, clean),
            );
        }
        true
    }

    pub fn toggle_favorite_selected(&mut self) {
        let Some(snip) = self.selected_snippet_mut() else {
            return;
        };
        snip.favorite = !snip.favorite;
        let fav = snip.favorite;
        let title = snip.title.clone();
        self.dirty = true;
        if self.filter == FilterCategory::Favorites && !fav {
            self.ensure_valid_selection();
        }
        self.set_status(
            StatusKind::Info,
            if fav {
                format!("Pinned '{}' to Favorites", title)
            } else {
                format!("Unpinned '{}' from Favorites", title)
            },
        );
    }

    pub fn duplicate_selected(&mut self) {
        let Some(src) = self.selected_snippet().cloned() else {
            return;
        };
        let id = self.next_id;
        self.next_id += 1;
        let dup = Snippet {
            id,
            title: format!("{} (Copy)", src.title),
            trigger: format!("{}2", src.trigger),
            category: src.category,
            tags: src.tags,
            body: src.body,
            favorite: false,
            use_count: 0,
        };
        let title = dup.title.clone();
        self.snippets.push(dup);
        self.dirty = true;
        self.select_snippet(id, false);
        self.set_status(StatusKind::Success, format!("Duplicated snippet as '{}'", title));
    }

    pub fn delete_selected(&mut self) {
        if self.snippets.len() <= 1 {
            self.set_status(
                StatusKind::Warning,
                String::from("Cannot delete the last remaining snippet"),
            );
            return;
        }
        let Some(pos) = self.snippets.iter().position(|s| s.id == self.selected_id) else {
            return;
        };
        let removed = self.snippets.remove(pos);
        self.dirty = true;
        let ids = self.filtered_ids();
        if let Some(&first) = ids.first() {
            self.select_snippet(first, false);
        } else if let Some(first) = self.snippets.first() {
            let fid = first.id;
            self.filter = FilterCategory::All;
            self.search.clear();
            self.select_snippet(fid, false);
        }
        self.set_status(
            StatusKind::Warning,
            format!("Deleted snippet '{}'", removed.title),
        );
    }

    pub fn start_new_editor(&mut self) {
        let default_cat = match self.filter {
            FilterCategory::Ai => Category::Ai,
            FilterCategory::Shell => Category::Shell,
            FilterCategory::Email => Category::Email,
            FilterCategory::Code => Category::Code,
            _ => Category::Ai,
        };
        self.editor = Some(EditorDraft {
            editing_id: None,
            title: String::new(),
            trigger: String::from(":"),
            category: default_cat,
            tags_text: String::from("custom"),
            body: String::from("Hello {{name=World}},\n"),
            favorite: false,
        });
        self.focus = FocusTarget::EditTitle;
        self.set_status(
            StatusKind::Info,
            String::from("Creating new snippet · Fill Title, Trigger, and {{variables}} then Save (Ctrl+S)"),
        );
    }

    pub fn start_edit_selected(&mut self) {
        let Some(snip) = self.selected_snippet().cloned() else {
            self.start_new_editor();
            return;
        };
        self.editor = Some(EditorDraft {
            editing_id: Some(snip.id),
            title: snip.title,
            trigger: snip.trigger,
            category: snip.category,
            tags_text: snip.tags.join(", "),
            body: snip.body,
            favorite: snip.favorite,
        });
        self.focus = FocusTarget::EditBody;
        self.set_status(
            StatusKind::Info,
            String::from("Editing template · Press Ctrl+S to save or Esc to cancel"),
        );
    }

    pub fn cancel_editor(&mut self) {
        if self.editor.take().is_some() {
            self.focus = FocusTarget::None;
            self.set_status(StatusKind::Info, String::from("Cancelled snippet editing"));
        }
    }

    pub fn save_editor(&mut self) -> bool {
        let Some(draft) = self.editor.clone() else {
            return false;
        };
        let title = draft.title.trim();
        let body = draft.body.trim_end();
        if title.is_empty() {
            self.set_status(
                StatusKind::Warning,
                String::from("Title cannot be empty — enter a snippet title before saving"),
            );
            self.sem_log
                .log_error(0, 51, "editor.save", "Snippet Title", "empty title");
            self.focus = FocusTarget::EditTitle;
            return false;
        }
        if body.is_empty() {
            self.set_status(
                StatusKind::Warning,
                String::from("Template body cannot be empty"),
            );
            self.sem_log
                .log_error(0, 51, "editor.save", "Template Body", "empty body");
            self.focus = FocusTarget::EditBody;
            return false;
        }
        let trigger = normalize_trigger(&draft.trigger);
        let tags = parse_tags(&draft.tags_text);

        let saved_id = if let Some(edit_id) = draft.editing_id {
            if let Some(snip) = self.snippets.iter_mut().find(|s| s.id == edit_id) {
                snip.title = title.to_string();
                snip.trigger = trigger;
                snip.category = draft.category;
                snip.tags = tags;
                snip.body = body.to_string();
                snip.favorite = draft.favorite;
                edit_id
            } else {
                let id = self.next_id;
                self.next_id += 1;
                self.snippets.push(Snippet {
                    id,
                    title: title.to_string(),
                    trigger,
                    category: draft.category,
                    tags,
                    body: body.to_string(),
                    favorite: draft.favorite,
                    use_count: 0,
                });
                id
            }
        } else {
            let id = self.next_id;
            self.next_id += 1;
            self.snippets.push(Snippet {
                id,
                title: title.to_string(),
                trigger,
                category: draft.category,
                tags,
                body: body.to_string(),
                favorite: draft.favorite,
                use_count: 0,
            });
            id
        };

        self.editor = None;
        self.dirty = true;
        self.filter = FilterCategory::All;
        self.search.clear();
        self.select_snippet(saved_id, true);
        self.set_status(
            StatusKind::Success,
            format!("Saved snippet '{}' to /home/.appdata/snipbox", title),
        );
        true
    }

    pub fn insert_var_placeholder_in_editor(&mut self) {
        if let Some(ed) = self.editor.as_mut() {
            let next_num = extract_variables(&ed.body).len() + 1;
            ed.body.push_str(&format!("{{{{var{}=value}}}}", next_num));
            self.focus = FocusTarget::EditBody;
            self.set_status(
                StatusKind::Info,
                format!("Inserted {{{{var{}=value}}}} token into template", next_num),
            );
        }
    }

    pub fn focus_next_var(&mut self) {
        if self.editor.is_some() {
            self.focus = match self.focus {
                FocusTarget::EditTitle => FocusTarget::EditTrigger,
                FocusTarget::EditTrigger => FocusTarget::EditTags,
                FocusTarget::EditTags => FocusTarget::EditBody,
                _ => FocusTarget::EditTitle,
            };
            self.describe_focus_status();
            return;
        }
        if self.var_specs.is_empty() {
            self.focus = FocusTarget::Search;
            self.describe_focus_status();
            return;
        }
        let next = match self.focus {
            FocusTarget::VarInput(i) => (i + 1) % self.var_specs.len(),
            _ => 0,
        };
        self.focus = FocusTarget::VarInput(next);
        self.describe_focus_status();
    }

    pub fn focus_prev_var(&mut self) {
        if self.editor.is_some() {
            self.focus = match self.focus {
                FocusTarget::EditBody => FocusTarget::EditTags,
                FocusTarget::EditTags => FocusTarget::EditTrigger,
                FocusTarget::EditTrigger => FocusTarget::EditTitle,
                _ => FocusTarget::EditBody,
            };
            self.describe_focus_status();
            return;
        }
        if self.var_specs.is_empty() {
            self.focus = FocusTarget::Search;
            self.describe_focus_status();
            return;
        }
        let len = self.var_specs.len();
        let prev = match self.focus {
            FocusTarget::VarInput(i) => (i + len - 1) % len,
            _ => len - 1,
        };
        self.focus = FocusTarget::VarInput(prev);
        self.describe_focus_status();
    }

    fn describe_focus_status(&mut self) {
        match self.focus {
            FocusTarget::Search => {
                self.set_status(
                    StatusKind::Info,
                    String::from("Search focused · Type :trigger, title, or #tag (Esc to clear)"),
                );
            }
            FocusTarget::VarInput(idx) => {
                if let Some(spec) = self.var_specs.get(idx) {
                    let name = spec.name.clone();
                    self.set_status(
                        StatusKind::Info,
                        format!("Editing variable {{{{{}}}}} · Type to live-update preview", name),
                    );
                }
            }
            FocusTarget::EditTitle => {
                self.set_status(StatusKind::Info, String::from("Editing snippet title"));
            }
            FocusTarget::EditTrigger => {
                self.set_status(StatusKind::Info, String::from("Editing trigger keyword (e.g. :deploy)"));
            }
            FocusTarget::EditTags => {
                self.set_status(StatusKind::Info, String::from("Editing comma-separated tags"));
            }
            FocusTarget::EditBody => {
                self.set_status(StatusKind::Info, String::from("Editing template body · Use {{name=default}}"));
            }
            FocusTarget::None => {}
        }
    }

    pub fn paste_into_focused(&mut self, text: &str) -> bool {
        let single_line: String = text
            .chars()
            .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
            .take(120)
            .collect();
        let trimmed = single_line.trim();
        if trimmed.is_empty() {
            self.set_status(
                StatusKind::Warning,
                String::from("FreeModOS clipboard is empty"),
            );
            return false;
        }
        match self.focus {
            FocusTarget::Search => {
                let mut combined = self.search.clone();
                combined.push_str(trimmed);
                self.set_search(&combined);
            }
            FocusTarget::VarInput(idx) if idx < self.var_values.len() => {
                self.var_values[idx] = trimmed.chars().take(96).collect();
                if let Some(p) = self.var_pristine.get_mut(idx) {
                    *p = false;
                }
                let name = self.var_specs[idx].name.clone();
                self.set_status(
                    StatusKind::Success,
                    format!("Pasted clipboard into {{{{{}}}}}", name),
                );
            }
            FocusTarget::EditTitle => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.title = format!("{}{}", ed.title, trimmed).chars().take(48).collect();
                    self.set_status(StatusKind::Success, String::from("Pasted clipboard into title"));
                }
            }
            FocusTarget::EditTrigger => {
                if let Some(ed) = self.editor.as_mut() {
                    let clean: String = trimmed.chars().filter(|c| *c != ' ').collect();
                    ed.trigger = format!("{}{}", ed.trigger, clean).chars().take(20).collect();
                    self.set_status(StatusKind::Success, String::from("Pasted clipboard into trigger"));
                }
            }
            FocusTarget::EditTags => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.tags_text = format!("{}{}", ed.tags_text, trimmed).chars().take(64).collect();
                    self.set_status(StatusKind::Success, String::from("Pasted clipboard into tags"));
                }
            }
            FocusTarget::EditBody => {
                if let Some(ed) = self.editor.as_mut() {
                    let remain = 1200usize.saturating_sub(ed.body.len());
                    let add: String = text.chars().take(remain).collect();
                    ed.body.push_str(&add);
                    self.set_status(StatusKind::Success, String::from("Pasted clipboard into template body"));
                }
            }
            _ => {
                if !self.var_values.is_empty() {
                    self.var_values[0] = trimmed.chars().take(96).collect();
                    self.var_pristine[0] = false;
                    self.focus = FocusTarget::VarInput(0);
                    let name = self.var_specs[0].name.clone();
                    self.set_status(
                        StatusKind::Success,
                        format!("Pasted clipboard into {{{{{}}}}}", name),
                    );
                } else {
                    return false;
                }
            }
        }
        true
    }

    pub fn type_char(&mut self, ch: char) -> bool {
        if ch.is_control() && ch != '\n' {
            return false;
        }
        match self.focus {
            FocusTarget::Search => {
                if ch == '\n' || self.search.len() >= 48 {
                    return false;
                }
                self.search.push(ch);
                self.list_scroll = 0;
                self.ensure_valid_selection();
                let hits = self.filtered_ids().len();
                self.set_status(
                    StatusKind::Info,
                    format!("Search '{}' -> {} match(es)", self.search, hits),
                );
                true
            }
            FocusTarget::VarInput(idx) => {
                if ch == '\n' || idx >= self.var_values.len() {
                    return false;
                }
                if self.var_pristine.get(idx).copied().unwrap_or(false) {
                    self.var_values[idx].clear();
                    self.var_pristine[idx] = false;
                }
                if self.var_values[idx].len() < 96 {
                    self.var_values[idx].push(ch);
                    let name = self.var_specs[idx].name.clone();
                    let val = self.var_values[idx].clone();
                    self.set_status(
                        StatusKind::Info,
                        format!("Live preview updated: {{{{{}}}}} = \"{}\"", name, val),
                    );
                    return true;
                }
                false
            }
            FocusTarget::EditTitle => {
                if ch == '\n' {
                    return false;
                }
                if let Some(ed) = self.editor.as_mut() {
                    if ed.title.len() < 48 {
                        ed.title.push(ch);
                        return true;
                    }
                }
                false
            }
            FocusTarget::EditTrigger => {
                if ch == '\n' || ch == ' ' {
                    return false;
                }
                if let Some(ed) = self.editor.as_mut() {
                    if ed.trigger.len() < 20 {
                        ed.trigger.push(ch);
                        return true;
                    }
                }
                false
            }
            FocusTarget::EditTags => {
                if ch == '\n' {
                    return false;
                }
                if let Some(ed) = self.editor.as_mut() {
                    if ed.tags_text.len() < 64 {
                        ed.tags_text.push(ch);
                        return true;
                    }
                }
                false
            }
            FocusTarget::EditBody => {
                if let Some(ed) = self.editor.as_mut() {
                    if ed.body.len() < 1200 {
                        ed.body.push(ch);
                        return true;
                    }
                }
                false
            }
            FocusTarget::None => {
                // Typing with no explicit focus jumps smoothly into first variable (if any) or search!
                if ch == '\n' {
                    return false;
                }
                if !self.var_values.is_empty() {
                    self.focus = FocusTarget::VarInput(0);
                    return self.type_char(ch);
                }
                self.focus = FocusTarget::Search;
                self.type_char(ch)
            }
        }
    }

    pub fn backspace(&mut self) -> bool {
        match self.focus {
            FocusTarget::Search => {
                if self.search.pop().is_some() {
                    self.list_scroll = 0;
                    self.ensure_valid_selection();
                    return true;
                }
                false
            }
            FocusTarget::VarInput(idx) if idx < self.var_values.len() => {
                if self.var_pristine.get(idx).copied().unwrap_or(false) {
                    self.var_values[idx].clear();
                    self.var_pristine[idx] = false;
                    return true;
                }
                self.var_values[idx].pop().is_some()
            }
            FocusTarget::EditTitle => self
                .editor
                .as_mut()
                .map(|e| e.title.pop().is_some())
                .unwrap_or(false),
            FocusTarget::EditTrigger => self
                .editor
                .as_mut()
                .map(|e| e.trigger.pop().is_some())
                .unwrap_or(false),
            FocusTarget::EditTags => self
                .editor
                .as_mut()
                .map(|e| e.tags_text.pop().is_some())
                .unwrap_or(false),
            FocusTarget::EditBody => self
                .editor
                .as_mut()
                .map(|e| e.body.pop().is_some())
                .unwrap_or(false),
            _ => false,
        }
    }
}

// --- Safe, lossless line-record persistence codec (zero external crates) ---

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '|' => out.push_str("\\p"),
            _ => out.push(ch),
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
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('p') => out.push('|'),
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

pub fn serialize_snippets(snippets: &[Snippet]) -> String {
    let mut out = String::from("SNIPBOX-V1\n");
    for s in snippets {
        let fav = if s.favorite { 1 } else { 0 };
        let tags = s.tags.join(",");
        out.push_str(&format!(
            "{}|{}|{}|{}|{}|{}|{}|{}\n",
            s.id,
            s.category.key(),
            fav,
            s.use_count,
            escape_field(&s.trigger),
            escape_field(&s.title),
            escape_field(&tags),
            escape_field(&s.body),
        ));
    }
    out
}

pub fn deserialize_snippets(raw: &str) -> Option<Vec<Snippet>> {
    let mut lines = raw.lines();
    let header = lines.next()?.trim();
    if header != "SNIPBOX-V1" {
        return None;
    }
    let mut out = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.split('|').collect();
        if parts.len() != 8 {
            continue;
        }
        let Ok(id) = parts[0].parse::<u32>() else {
            continue;
        };
        let category = Category::from_key(parts[1]);
        let favorite = parts[2] == "1";
        let use_count = parts[3].parse::<u32>().unwrap_or(0);
        let trigger = normalize_trigger(&unescape_field(parts[4]));
        let title = unescape_field(parts[5]);
        let tags = parse_tags(&unescape_field(parts[6]));
        let body = unescape_field(parts[7]);
        if title.is_empty() || body.is_empty() {
            continue;
        }
        out.push(Snippet {
            id,
            title,
            trigger,
            category,
            tags,
            body,
            favorite,
            use_count,
        });
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_variables_with_and_without_defaults() {
        let tpl = "Hi {{user=Alice}}, deploy {{service}} to {{env=prod}} ({{user}})!";
        let vars = extract_variables(tpl);
        assert_eq!(vars.len(), 3);
        assert_eq!(vars[0].name, "user");
        assert_eq!(vars[0].default_val, "Alice");
        assert_eq!(vars[1].name, "service");
        assert_eq!(vars[1].default_val, "");
        assert_eq!(vars[2].name, "env");
        assert_eq!(vars[2].default_val, "prod");
    }

    #[test]
    fn malformed_braces_never_panic_and_stay_literal() {
        let tricky = "Start {{unclosed and {{}} and {{=bad}} and {{ok=yes}} and {{a\nb}} end";
        let vars = extract_variables(tricky);
        assert_eq!(vars.len(), 1);
        assert_eq!(vars[0].name, "ok");
        assert_eq!(vars[0].default_val, "yes");
        let (expanded, _) = expand_template(tricky, &[], None);
        assert!(expanded.contains("{{unclosed"));
        assert!(expanded.contains("yes"));
        assert!(expanded.contains("{{a\nb}}"));
    }

    #[test]
    fn live_expansion_substitutes_repeated_and_clipboard_vars() {
        let tpl = "Cmd: {{svc=api}} && logs {{svc}} | err: {{clip=none}}";
        let pairs = vec![(String::from("svc"), String::from("billing-worker"))];
        let (expanded, segs) = expand_template(tpl, &pairs, Some("timeout at line 42"));
        assert_eq!(
            expanded,
            "Cmd: billing-worker && logs billing-worker | err: timeout at line 42"
        );
        let sub_count = segs
            .iter()
            .filter(|s| matches!(s, ExpandedSegment::Substituted { is_placeholder: false, .. }))
            .count();
        assert_eq!(sub_count, 3);
    }

    #[test]
    fn search_prioritizes_exact_trigger_and_category_filter() {
        let mut st = AppState::new(None);
        st.search = String::from(":docker");
        let ids = st.filtered_ids();
        assert!(!ids.is_empty());
        let top = st.snippets.iter().find(|s| s.id == ids[0]).unwrap();
        assert_eq!(top.trigger, ":docker");

        st.search.clear();
        st.set_filter(FilterCategory::Shell);
        let shell_ids = st.filtered_ids();
        assert!(shell_ids.len() >= 3);
        for id in shell_ids {
            let s = st.snippets.iter().find(|x| x.id == id).unwrap();
            assert_eq!(s.category, Category::Shell);
        }
    }

    #[test]
    fn typing_into_pristine_var_replaces_default_and_updates_preview() {
        let mut st = AppState::new(None);
        // Select Docker Compose snippet (id=2).
        st.select_snippet(2, true);
        assert_eq!(st.focus, FocusTarget::VarInput(0));
        // First variable in :docker is `env` (default "staging").
        assert_eq!(st.var_specs[0].name, "env");
        assert_eq!(st.var_values[0], "staging");
        for ch in "production".chars() {
            assert!(st.type_char(ch));
        }
        assert_eq!(st.var_values[0], "production");
        let (expanded, _, stats) = st.expand_selected(None);
        assert!(expanded.contains("compose.production.yml"));
        assert!(!expanded.contains("compose.staging.yml"));
        assert_eq!(stats.vars_total, 3);
        assert_eq!(stats.vars_filled, 3);
    }

    #[test]
    fn create_edit_duplicate_and_delete_snippet_lifecycle() {
        let mut st = AppState::new(None);
        let initial_len = st.snippets.len();

        st.start_new_editor();
        if let Some(ed) = st.editor.as_mut() {
            ed.title = String::from("Release Notes");
            ed.trigger = String::from("relnotes");
            ed.category = Category::Code;
            ed.tags_text = String::from("release, changelog");
            ed.body = String::from("Release v{{ver=1.0.0}}:\n- {{highlight=Fast launch}}");
        }
        assert!(st.save_editor());
        assert_eq!(st.snippets.len(), initial_len + 1);
        let saved = st.selected_snippet().unwrap();
        assert_eq!(saved.trigger, ":relnotes");
        assert_eq!(st.var_specs.len(), 2);

        st.duplicate_selected();
        assert_eq!(st.snippets.len(), initial_len + 2);
        assert!(st.selected_snippet().unwrap().title.ends_with("(Copy)"));

        st.delete_selected();
        assert_eq!(st.snippets.len(), initial_len + 1);
    }

    #[test]
    fn persistence_round_trips_multiline_pipes_and_backslashes() {
        let mut list = default_snippets();
        list.push(Snippet {
            id: 99,
            title: String::from("Pipe | Backslash \\ Test"),
            trigger: String::from(":pipe"),
            category: Category::Shell,
            tags: vec![String::from("awk"), String::from("pipe")],
            body: String::from("cat {{file=a.log}} | grep \"a\\\\b\"\necho done"),
            favorite: true,
            use_count: 42,
        });
        let raw = serialize_snippets(&list);
        let decoded = deserialize_snippets(&raw).expect("valid serialized payload");
        assert_eq!(decoded.len(), list.len());
        let last = decoded.last().unwrap();
        assert_eq!(last.id, 99);
        assert_eq!(last.title, "Pipe | Backslash \\ Test");
        assert_eq!(last.body, "cat {{file=a.log}} | grep \"a\\\\b\"\necho done");
        assert_eq!(last.use_count, 42);
        assert!(last.favorite);
    }

    #[test]
    fn corrupt_persistence_returns_none_and_defaults_still_load() {
        assert!(deserialize_snippets("GARBAGE DATA\n1|2|3").is_none());
        assert!(deserialize_snippets("SNIPBOX-V1\n").is_none());
        let st = AppState::new(deserialize_snippets("corrupt"));
        assert_eq!(st.snippets.len(), 10);
        assert!(st.selected_snippet().is_some());
    }

    #[test]
    fn sort_pin_reset_paste_backspace_and_editor_controls_work() {
        let mut st = AppState::new(None);
        assert_eq!(st.count_for_filter(FilterCategory::All), 10);
        assert_eq!(Category::Ai.label(), "AI");

        // Sort cycling: Usage -> Pinned -> Alpha -> Usage
        assert_eq!(st.sort.label(), "Top Used");
        st.cycle_sort();
        assert_eq!(st.sort, SortMode::Pinned);
        st.cycle_sort();
        assert_eq!(st.sort, SortMode::Alpha);
        let alpha_ids = st.filtered_ids();
        let first_alpha = st.snippets.iter().find(|s| s.id == alpha_ids[0]).unwrap();
        assert_eq!(first_alpha.title, "AI Code Review Prompt");
        st.cycle_sort();
        assert_eq!(st.sort, SortMode::Usage);

        // Selection stepping, scrolling, pinning, copy recording
        st.step_selection(1, 6);
        assert_eq!(st.selected_id, 2);
        st.scroll_list(2, 6);
        assert_eq!(st.list_scroll, 2);
        st.scroll_list(-2, 6);
        assert_eq!(st.list_scroll, 0);

        let was_fav = st.selected_snippet().unwrap().favorite;
        st.toggle_favorite_selected();
        assert_eq!(st.selected_snippet().unwrap().favorite, !was_fav);

        // Paste clipboard into focused variable, backspace, and reset
        assert!(st.paste_into_focused("prod-eu\nignored-newline"));
        assert_eq!(st.var_values[0], "prod-eu ignored-newline");
        assert!(st.backspace());
        assert!(st.var_values[0].ends_with("newlin"));
        st.reset_variables();
        assert_eq!(st.var_values[0], "staging");

        let (expanded, _, stats) = st.expand_selected(None);
        assert!(stats.chars > 20 && stats.words > 5 && stats.lines >= 2);
        st.record_copy(expanded.len(), false);
        assert_eq!(st.last_copied_len, expanded.len());

        // Editor flow: edit selected, cycle focus, insert var placeholder, cancel
        st.start_edit_selected();
        st.focus = FocusTarget::EditTitle;
        st.focus_next_var();
        assert_eq!(st.focus, FocusTarget::EditTrigger);
        st.focus_next_var();
        assert_eq!(st.focus, FocusTarget::EditTags);
        st.focus_next_var();
        assert_eq!(st.focus, FocusTarget::EditBody);
        st.insert_var_placeholder_in_editor();
        assert!(st.editor.as_ref().unwrap().body.contains("{{var4=value}}"));
        st.cancel_editor();
        assert!(st.editor.is_none());
    }
}
