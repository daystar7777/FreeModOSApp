//! Pure state machine & application controller for KeyFlux Studio v1.0.0.
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

#![deny(clippy::float_arithmetic)]

use crate::{
    cli::{AOF_PATH, SNAP_PATH},
    layout::{
        FocusTarget, Hit, Layout, TypeFilter, ViewTab, VISIBLE_CONSOLE_LINES, VISIBLE_KEYS, WIN_H,
        WIN_W,
    },
    resp::split_console_commands,
    semantic::{
        NODE_BTN_ADD_KEY, NODE_BTN_CLEAR, NODE_BTN_CON_DOWN, NODE_BTN_CON_UP, NODE_BTN_DELETE_KEY,
        NODE_BTN_EXPIRE_60, NODE_BTN_KEYS_DOWN, NODE_BTN_KEYS_UP, NODE_BTN_PERSIST_KEY,
        NODE_BTN_PER_FLUSH, NODE_BTN_PER_RESEED, NODE_BTN_PS_PUBLISH, NODE_BTN_PS_SUB_TOGGLE,
        NODE_BTN_REWRITE_AOF, NODE_BTN_RUN, NODE_BTN_SAVE_SNAP, NODE_BTN_SRV_SELFTEST, NODE_BTN_SRV_START_STOP, NODE_BTN_STRM_ACK,
        NODE_BTN_STRM_ADD, NODE_BTN_STRM_READ, NODE_BTN_TOGGLE_SRV, NODE_DB_PILL_BASE,
        NODE_DYNAMIC_BASE, NODE_INPUT_CMD, NODE_INPUT_FILTER, NODE_PRESET_BASE, NODE_TAB_KEYS,
        NODE_TYPE_PILL_BASE,
    },
    server::RedisServer,
    store::{format_bytes_human, format_ttl_human, match_glob, Value, ValueKind},
};
use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::{
    contains_secret_pattern, parse_adjust_delta, sanitize_utf8, LogActor, LogKind, LogLevel,
    SemanticLogger, LOG_DETAIL_MAX, NID_APP_CTL,
};

pub const CMD_MAX_BYTES: usize = 512;
pub const FILTER_MAX_BYTES: usize = 64;

pub const CMD_PRESETS: [(&str, &str); 5] = [
    (
        "1. Lock + TTL (SET NX)",
        "SET lock:release worker-01 NX PX 30000; PTTL lock:release; GET lock:release",
    ),
    (
        "2. ZSet Top Ranking",
        "ZINCRBY leaderboard:latency -0.3 keyflux; ZRANGE leaderboard:latency 0 -1 WITHSCORES",
    ),
    (
        "3. Stream + XACK Queue",
        "XADD stream:agent_events * agent qa task verify_resp3; XLEN stream:agent_events",
    ),
    (
        "4. Lua EVAL Lock Free",
        "SET tmp:lk ok1; EVAL \"if redis.call('GET',KEYS[1])==ARGV[1] then return redis.call('DEL',KEYS[1]) else return 0 end\" 1 tmp:lk ok1",
    ),
    (
        "5. HLL + Bitmap Ops",
        "PFADD hll:visitors:daily visitor-901 visitor-902; PFCOUNT hll:visitors:daily; SETBIT bits:feature_flags 19 1; BITCOUNT bits:feature_flags",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Info,
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEffect {
    SaveSnapshot,
    RewriteAof,
    StartServer(u16),
    StopServer,
    RunTcpSelfTest,
}

#[derive(Debug, Clone)]
pub struct KeySummaryRow {
    pub key: String,
    pub kind: ValueKind,
    pub ttl_text: String,
    pub size_text: String,
    pub preview: String,
}

/// Returns `true` if a parsed RESP command carries authentication credentials,
/// password configuration, or common secret patterns.
pub fn is_sensitive_resp_argv(argv: &[Vec<u8>]) -> bool {
    let Some(first) = argv.first() else {
        return false;
    };
    let cmd_upper = String::from_utf8_lossy(first).to_ascii_uppercase();
    if cmd_upper == "AUTH" {
        return true;
    }
    if cmd_upper == "CONFIG"
        && argv
            .get(1)
            .is_some_and(|a| String::from_utf8_lossy(a).eq_ignore_ascii_case("SET"))
        && argv.get(2).is_some_and(|a| {
            let k = String::from_utf8_lossy(a).to_ascii_uppercase();
            k.contains("PASS") || k.contains("AUTH") || k.contains("SECRET") || k.contains("TOKEN")
        })
    {
        return true;
    }
    if cmd_upper == "HELLO"
        && argv
            .iter()
            .skip(1)
            .any(|a| String::from_utf8_lossy(a).eq_ignore_ascii_case("AUTH"))
    {
        return true;
    }
    if cmd_upper == "ACL"
        && argv
            .get(1)
            .is_some_and(|a| String::from_utf8_lossy(a).eq_ignore_ascii_case("SETUSER"))
    {
        return true;
    }
    let joined = argv
        .iter()
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    contains_secret_pattern(&joined)
}

/// Returns `true` if a raw console or `NID_APP_CTL` command string carries a Redis
/// password (`AUTH`, `CONFIG SET requirepass`, `HELLO ... AUTH`, `ACL SETUSER`)
/// or general secret pattern.
pub fn is_sensitive_command_text(raw: &str) -> bool {
    if contains_secret_pattern(raw) {
        return true;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Strip optional leading `exec ` wrapper from `NID_APP_CTL` commands.
    let body = if trimmed.len() >= 5
        && trimmed[..4].eq_ignore_ascii_case("exec")
        && trimmed.as_bytes()[4].is_ascii_whitespace()
    {
        trimmed[5..].trim_start()
    } else {
        trimmed
    };
    if let Ok(cmds) = split_console_commands(body) {
        if cmds.iter().any(|argv| is_sensitive_resp_argv(argv)) {
            return true;
        }
    }
    // Fallback token scan for incomplete/unbalanced quotes or multi-line input.
    for seg in body.split([';', '\n', '\r']) {
        let mut it = seg.split_whitespace();
        let Some(first) = it.next() else {
            continue;
        };
        if first.eq_ignore_ascii_case("AUTH") {
            return true;
        }
        if first.eq_ignore_ascii_case("CONFIG") {
            if let (Some(sub), Some(key)) = (it.next(), it.next()) {
                if sub.eq_ignore_ascii_case("SET") {
                    let ku = key.to_ascii_uppercase();
                    if ku.contains("PASS")
                        || ku.contains("AUTH")
                        || ku.contains("SECRET")
                        || ku.contains("TOKEN")
                    {
                        return true;
                    }
                }
            }
        }
        if first.eq_ignore_ascii_case("HELLO") && it.any(|tok| tok.eq_ignore_ascii_case("AUTH")) {
            return true;
        }
        if first.eq_ignore_ascii_case("ACL")
            && it.next().is_some_and(|s| s.eq_ignore_ascii_case("SETUSER"))
        {
            return true;
        }
    }
    false
}

/// Produce `(target, detail, is_sensitive)` for recording a RESP command in `SemanticLogger`.
pub fn redact_resp_argv_for_log(argv: &[Vec<u8>]) -> (String, String, bool) {
    let cmd_upper = argv
        .first()
        .map(|a| String::from_utf8_lossy(a).to_ascii_uppercase())
        .unwrap_or_else(|| String::from("CMD"));
    if is_sensitive_resp_argv(argv) {
        let target = if cmd_upper == "CONFIG" {
            let key = argv
                .get(2)
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .unwrap_or_else(|| String::from("requirepass"));
            format!("CONFIG SET {key}")
        } else {
            cmd_upper
        };
        return (target, String::from("[REDACTED]"), true);
    }
    let joined = argv
        .iter()
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    (cmd_upper, sanitize_utf8(&joined, LOG_DETAIL_MAX), false)
}

/// Human-readable redacted command string for console transcript & command editor.
pub fn redact_console_cmd_display(argv: &[Vec<u8>]) -> String {
    let (target, detail, sensitive) = redact_resp_argv_for_log(argv);
    if sensitive {
        format!("{target} [REDACTED]")
    } else {
        detail
    }
}

pub struct KeyFluxState {
    pub server: RedisServer,
    pub layout: Layout,
    pub tab: ViewTab,
    pub focus: FocusTarget,

    pub active_db: usize,
    pub type_filter: TypeFilter,
    pub filter_pattern: String,
    pub key_rows: Vec<KeySummaryRow>,
    pub selected_key_idx: usize,
    pub key_scroll: usize,
    pub added_counter: u32,

    pub cmd_input: String,
    pub console_lines: Vec<String>,
    pub console_scroll: usize,

    pub pubsub_channel: String,
    pub pubsub_seq: u32,
    pub local_sub_active: bool,
    pub local_sub_cid: Option<u32>,

    // Live TCP :6379 server state
    pub tcp_running: bool,
    pub tcp_port: u16,
    pub tcp_bind_addr: String,
    pub tcp_clients_count: usize,
    pub tcp_total_accepted: u64,
    pub tcp_bytes_rx: u64,
    pub tcp_bytes_tx: u64,

    pub exec_status: String,
    pub status_tone: StatusTone,
    pub status_msg: String,
    pub pending_effect: Option<AppEffect>,

    /// Bounded, redacted OS-native Semantic Log v1 ring buffer.
    pub sem_log: SemanticLogger,
}

impl KeyFluxState {
    pub fn new(server: RedisServer, boot_msg: String) -> Self {
        let mut st = Self {
            server,
            layout: Layout::compute(WIN_W, WIN_H),
            tab: ViewTab::KeyExplorer,
            focus: FocusTarget::KeyList,
            active_db: 0,
            type_filter: TypeFilter::All,
            filter_pattern: String::from("*"),
            key_rows: Vec::new(),
            selected_key_idx: 0,
            key_scroll: 0,
            added_counter: 1,
            cmd_input: String::from(CMD_PRESETS[0].1),
            console_lines: vec![
                String::from("KeyFlux v1.0.0 RESP2/RESP3 Console ready (Ctrl+Enter to run)"),
                String::from("Tip: Separate multiple commands with ';' or newline, or click a sidebar preset."),
            ],
            console_scroll: 0,
            pubsub_channel: String::from("agent:events"),
            pubsub_seq: 1,
            local_sub_active: false,
            local_sub_cid: None,
            tcp_running: false,
            tcp_port: 6379,
            tcp_bind_addr: String::from("127.0.0.1:6379"),
            tcp_clients_count: 0,
            tcp_total_accepted: 0,
            tcp_bytes_rx: 0,
            tcp_bytes_tx: 0,
            exec_status: String::from(":6379 READY"),
            status_tone: StatusTone::Ok,
            status_msg: boot_msg.clone(),
            pending_effect: None,
            sem_log: SemanticLogger::new("keyflux"),
        };
        // Open an internal dashboard subscriber so Pub/Sub Publish shows live delivery immediately!
        if let Ok(cid) = st.server.open_client(String::from("studio:sub")) {
            st.local_sub_cid = Some(cid);
            let _ = st.server.exec_single(
                cid,
                vec![b"SUBSCRIBE".to_vec(), st.pubsub_channel.as_bytes().to_vec()],
            );
            st.local_sub_active = true;
            // Seed 1 initial welcome publish event so Tab 3 looks alive right away
            let _ = st.server.exec_single(
                1,
                vec![
                    b"PUBLISH".to_vec(),
                    st.pubsub_channel.as_bytes().to_vec(),
                    b"KeyFlux v1.0.0 studio online".to_vec(),
                ],
            );
        }
        st.refresh_keys();
        let start_detail = format!(
            "db0={} keys | {}",
            st.server.ks.db_size_peek(0),
            boot_msg
        );
        let ts = st.now_ms();
        st.sem_log.record(
            ts,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            false,
            "app.start",
            "keyflux",
            &start_detail,
        );
        st
    }

    #[inline]
    pub fn now_ms(&self) -> u64 {
        self.server.ks.now_ms
    }

    pub fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
        self.status_tone = tone;
        self.status_msg = msg.into();
    }

    pub fn take_effect(&mut self) -> Option<AppEffect> {
        self.pending_effect.take()
    }

    pub fn set_tab(&mut self, tab: ViewTab) {
        self.set_tab_with_actor(tab, LogActor::App);
    }

    pub fn set_tab_with_actor(&mut self, tab: ViewTab, actor: LogActor) {
        self.tab = tab;
        if tab == ViewTab::RespConsole {
            self.focus = FocusTarget::CmdInput;
        } else if self.focus == FocusTarget::CmdInput {
            self.focus = FocusTarget::KeyList;
        }
        self.refresh_keys();
        let ts = self.now_ms();
        let tab_idx = ViewTab::ALL
            .iter()
            .position(|&t| t == tab)
            .unwrap_or(0) as u32;
        if actor == LogActor::Human {
            self.sem_log.log_human(
                ts,
                NODE_TAB_KEYS + tab_idx,
                "tab.select",
                tab.slug(),
                tab.label(),
            );
        } else if actor == LogActor::Agent {
            self.sem_log
                .log_state(ts, "tab.select", tab.slug(), tab.label());
        }
    }

    pub fn select_db(&mut self, db: usize) {
        self.select_db_with_actor(db, LogActor::App);
    }

    pub fn select_db_with_actor(&mut self, db: usize, actor: LogActor) {
        if db >= 16 {
            let ts = self.now_ms();
            self.sem_log.log_error(
                ts,
                NID_APP_CTL,
                "db.select",
                &format!("db{db}"),
                "invalid database index (0..15)",
            );
            return;
        }
        self.active_db = db;
        let _ = self.server.exec_single(
            1,
            vec![b"SELECT".to_vec(), format!("{db}").into_bytes()],
        );
        self.key_scroll = 0;
        self.selected_key_idx = 0;
        self.refresh_keys();
        let msg = format!("Switched to DB {db} ({} key(s))", self.key_rows.len());
        self.set_status(StatusTone::Info, msg.clone());
        let ts = self.now_ms();
        let nid = if db < 4 {
            NODE_DB_PILL_BASE + db as u32
        } else {
            NID_APP_CTL
        };
        if actor == LogActor::Human {
            self.sem_log
                .log_human(ts, nid, "db.select", &format!("db{db}"), &msg);
        }
        self.sem_log
            .log_cmd(ts, actor, 0, "resp.exec", "SELECT", &format!("SELECT {db}"));
    }

    pub fn set_type_filter(&mut self, tf: TypeFilter) {
        self.set_type_filter_with_actor(tf, LogActor::App);
    }

    pub fn set_type_filter_with_actor(&mut self, tf: TypeFilter, actor: LogActor) {
        self.type_filter = tf;
        self.key_scroll = 0;
        self.selected_key_idx = 0;
        self.refresh_keys();
        let ts = self.now_ms();
        let idx = TypeFilter::ALL
            .iter()
            .position(|&x| x == tf)
            .unwrap_or(0) as u32;
        let detail = format!("{} matches", self.key_rows.len());
        if actor == LogActor::Human {
            self.sem_log.log_human(
                ts,
                NODE_TYPE_PILL_BASE + idx,
                "filter.type",
                tf.slug(),
                &detail,
            );
        } else if actor == LogActor::Agent {
            self.sem_log
                .log_state(ts, "filter.type", tf.slug(), &detail);
        }
    }

    pub fn set_filter_pattern(&mut self, pat: &str) {
        self.set_filter_pattern_with_actor(pat, LogActor::App);
    }

    pub fn set_filter_pattern_with_actor(&mut self, pat: &str, actor: LogActor) {
        self.filter_pattern.clear();
        let trimmed = pat.trim();
        if trimmed.is_empty() {
            self.filter_pattern.push('*');
        } else {
            for ch in trimmed.chars().take(FILTER_MAX_BYTES) {
                self.filter_pattern.push(ch);
            }
        }
        self.key_scroll = 0;
        self.selected_key_idx = 0;
        self.refresh_keys();
        let ts = self.now_ms();
        let pat_copy = self.filter_pattern.clone();
        let detail = format!("{} matches", self.key_rows.len());
        if actor == LogActor::Human {
            self.sem_log.log_human(
                ts,
                NODE_INPUT_FILTER,
                "filter.pattern",
                &pat_copy,
                &detail,
            );
        } else if actor == LogActor::Agent {
            self.sem_log
                .log_state(ts, "filter.pattern", &pat_copy, &detail);
        }
    }

    pub fn refresh_keys(&mut self) {
        self.server.ks.active_expire_cycle();
        let db = self.active_db;
        let pat = if self.filter_pattern.trim().is_empty() {
            "*"
        } else {
            self.filter_pattern.trim()
        };
        // If user entered plain substring without glob chars, wrap with `*...*` for friendly search!
        let effective_pat = if !pat.contains('*') && !pat.contains('?') && !pat.contains('[') {
            format!("*{pat}*")
        } else {
            String::from(pat)
        };
        let now = self.server.ks.now_ms;
        let mut rows = Vec::new();
        if let Some(slot) = self.server.ks.dbs.get(db) {
            for (k, e) in &slot.entries {
                if !match_glob(effective_pat.as_bytes(), k) {
                    continue;
                }
                let kind = e.value.kind();
                let matches_type = match self.type_filter {
                    TypeFilter::All => true,
                    TypeFilter::Str => kind == ValueKind::String,
                    TypeFilter::Hash => kind == ValueKind::Hash,
                    TypeFilter::List => kind == ValueKind::List,
                    TypeFilter::Set => kind == ValueKind::Set,
                    TypeFilter::ZSet => kind == ValueKind::ZSet,
                    TypeFilter::Stream => kind == ValueKind::Stream,
                    TypeFilter::Hll => kind == ValueKind::HyperLogLog,
                };
                if !matches_type {
                    continue;
                }
                let pttl = match e.expires_at_ms {
                    None => -1,
                    Some(ts) => ts.saturating_sub(now) as i64,
                };
                rows.push(KeySummaryRow {
                    key: String::from_utf8_lossy(k).into_owned(),
                    kind,
                    ttl_text: format_ttl_human(pttl),
                    size_text: format_bytes_human(e.value.approx_bytes()),
                    preview: e.value.preview_one_line(40),
                });
            }
        }
        self.key_rows = rows;
        if self.selected_key_idx >= self.key_rows.len() {
            self.selected_key_idx = self.key_rows.len().saturating_sub(1);
        }
        let max_scroll = self.key_rows.len().saturating_sub(VISIBLE_KEYS);
        if self.key_scroll > max_scroll {
            self.key_scroll = max_scroll;
        }
    }

    pub fn visible_key_count(&self) -> usize {
        self.key_rows
            .len()
            .saturating_sub(self.key_scroll)
            .min(VISIBLE_KEYS)
    }

    pub fn selected_key_name(&self) -> Option<&str> {
        self.key_rows.get(self.selected_key_idx).map(|r| r.key.as_str())
    }

    pub fn selected_key_detail_lines(&self) -> Vec<String> {
        let Some(kname) = self.selected_key_name() else {
            return vec![String::from("No key selected. Click '+ Add Key' or run a command.")];
        };
        let Some(entry) = self.server.ks.dbs[self.active_db].entries.get(kname.as_bytes()) else {
            return vec![String::from("(Key expired or deleted)")];
        };
        entry.value.detail_lines()
    }

    /// Execute one or more semicolon/newline-separated RESP commands from ANY tab
    /// without switching tabs, updating console transcript, key explorer, and `sem_log`
    /// (with automatic redaction for `AUTH` / `CONFIG SET requirepass` / password patterns).
    pub fn exec_resp_command(&mut self, cmd_str: &str, actor: LogActor) -> Result<String, String> {
        let src = cmd_str.trim();
        let ts = self.now_ms();
        if src.is_empty() {
            self.set_status(StatusTone::Warn, "Command buffer is empty.");
            self.sem_log
                .log_error(ts, NODE_BTN_RUN, "resp.exec", "console", "empty command");
            return Err(String::from("Command buffer is empty."));
        }

        let sensitive_raw = is_sensitive_command_text(src);
        if sensitive_raw {
            self.set_cmd_input("[REDACTED]");
        } else {
            self.set_cmd_input(src);
        }

        let cmds = match split_console_commands(src) {
            Ok(c) if !c.is_empty() => c,
            Ok(_) => {
                self.set_status(StatusTone::Warn, "Command buffer is empty.");
                self.sem_log
                    .log_error(ts, NODE_BTN_RUN, "resp.exec", "console", "empty command");
                return Err(String::from("Command buffer is empty."));
            }
            Err(e) => {
                let disp = if sensitive_raw { "[REDACTED]" } else { src };
                self.console_lines.push(format!("> {disp}"));
                self.console_lines.push(format!("(error) {e}"));
                self.scroll_console_to_bottom();
                self.set_status(StatusTone::Error, e.clone());
                self.sem_log
                    .log_error(ts, NODE_INPUT_CMD, "resp.parse", "console", &e);
                return Err(e);
            }
        };

        let mut had_err = false;
        let mut last_summary = String::new();
        for argv in cmds {
            let (log_target, log_detail, is_sensitive) = redact_resp_argv_for_log(&argv);
            let cmd_disp = redact_console_cmd_display(&argv);
            self.console_lines.push(format!("db{}> {cmd_disp}", self.active_db));

            let rep = self.server.exec_single(1, argv);
            let is_err = rep.is_error();
            if is_err {
                had_err = true;
            }
            let pretty = rep.format_pretty();
            for line in pretty.lines() {
                self.console_lines.push(String::from(line));
            }
            let first_line = pretty.lines().next().unwrap_or("OK");
            last_summary = String::from(first_line);

            let cmd_ts = self.now_ms();
            if is_sensitive {
                self.sem_log.record(
                    cmd_ts,
                    NID_APP_CTL,
                    0,
                    LogKind::Cmd,
                    LogLevel::Action,
                    actor,
                    true,
                    false,
                    "resp.exec",
                    &log_target,
                    "[REDACTED]",
                );
            } else {
                self.sem_log.log_cmd(
                    cmd_ts,
                    actor,
                    0,
                    "resp.exec",
                    &log_target,
                    &log_detail,
                );
            }
            if is_err {
                self.sem_log.log_error(
                    cmd_ts,
                    NID_APP_CTL,
                    "resp.err",
                    &log_target,
                    first_line,
                );
            }
        }

        // Keep console log bounded
        if self.console_lines.len() > 240 {
            let drop_n = self.console_lines.len() - 240;
            self.console_lines.drain(..drop_n);
        }
        self.scroll_console_to_bottom();

        // Sync active_db if user ran `SELECT N`
        if let Some(c) = self.server.client(1) {
            self.active_db = c.db;
        }
        self.refresh_keys();

        if self.server.pending_save_request {
            self.server.pending_save_request = false;
            self.request_save_snapshot(actor);
        } else if self.server.pending_aof_rewrite_request {
            self.server.pending_aof_rewrite_request = false;
            self.request_rewrite_aof(actor);
        }

        self.exec_status = format!("OK | {}k", self.server.ks.db_size_peek(self.active_db));
        if had_err {
            self.set_status(StatusTone::Error, last_summary.clone());
        } else {
            self.set_status(StatusTone::Ok, format!("Executed -> {last_summary}"));
        }
        Ok(last_summary)
    }

    pub fn run_console_cmd(&mut self, elapsed_us: u64) {
        self.run_console_cmd_with_actor(elapsed_us, LogActor::Human);
    }

    pub fn run_console_cmd_with_actor(&mut self, elapsed_us: u64, actor: LogActor) {
        let src = self.cmd_input.clone();
        if actor == LogActor::Human {
            let ts = self.now_ms();
            let preview = if is_sensitive_command_text(&src) {
                "[REDACTED]"
            } else {
                src.trim()
            };
            self.sem_log
                .log_human(ts, NODE_BTN_RUN, "console.run", "Run Cmd", preview);
        }
        let _ = self.exec_resp_command(&src, actor);
        if elapsed_us > 0 {
            self.exec_status = format!(
                "{elapsed_us}us | {}k",
                self.server.ks.db_size_peek(self.active_db)
            );
        }
    }

    fn scroll_console_to_bottom(&mut self) {
        self.console_scroll = self.console_lines.len().saturating_sub(VISIBLE_CONSOLE_LINES);
    }

    pub fn scroll_keys(&mut self, dir: &str, actor: LogActor) -> bool {
        let max_s = self.key_rows.len().saturating_sub(VISIBLE_KEYS);
        let d = dir.trim();
        let next = if d.eq_ignore_ascii_case("up")
            || d.eq_ignore_ascii_case("prev")
            || d == "-"
        {
            self.key_scroll.saturating_sub(4)
        } else if d.eq_ignore_ascii_case("down")
            || d.eq_ignore_ascii_case("next")
            || d == "+"
        {
            (self.key_scroll + 4).min(max_s)
        } else if d.eq_ignore_ascii_case("page_up") || d.eq_ignore_ascii_case("pageup") {
            self.key_scroll.saturating_sub(VISIBLE_KEYS)
        } else if d.eq_ignore_ascii_case("page_down") || d.eq_ignore_ascii_case("pagedown") {
            (self.key_scroll + VISIBLE_KEYS).min(max_s)
        } else if d.eq_ignore_ascii_case("top")
            || d.eq_ignore_ascii_case("home")
            || d.eq_ignore_ascii_case("start")
            || d.eq_ignore_ascii_case("min")
        {
            0
        } else if d.eq_ignore_ascii_case("bottom")
            || d.eq_ignore_ascii_case("end")
            || d.eq_ignore_ascii_case("max")
        {
            max_s
        } else if let Some(val) = parse_adjust_delta(d, self.key_scroll as i32, 4, 0, max_s as i32) {
            val as usize
        } else {
            let ts = self.now_ms();
            self.sem_log
                .log_error(ts, NID_APP_CTL, "scroll.keys", d, "invalid scroll direction");
            return false;
        };
        let nid = if next < self.key_scroll {
            NODE_BTN_KEYS_UP
        } else {
            NODE_BTN_KEYS_DOWN
        };
        self.key_scroll = next;
        let ts = self.now_ms();
        let detail = format!("dir={d} offset={}/{}", self.key_scroll, max_s);
        if actor == LogActor::Human {
            self.sem_log.log_human(ts, nid, "scroll", "keys", &detail);
        }
        true
    }

    pub fn scroll_console(&mut self, dir: &str, actor: LogActor) -> bool {
        let max_s = self.console_lines.len().saturating_sub(VISIBLE_CONSOLE_LINES);
        let d = dir.trim();
        let next = if d.eq_ignore_ascii_case("up")
            || d.eq_ignore_ascii_case("prev")
            || d == "-"
        {
            self.console_scroll.saturating_sub(5)
        } else if d.eq_ignore_ascii_case("down")
            || d.eq_ignore_ascii_case("next")
            || d == "+"
        {
            (self.console_scroll + 5).min(max_s)
        } else if d.eq_ignore_ascii_case("page_up") || d.eq_ignore_ascii_case("pageup") {
            self.console_scroll.saturating_sub(VISIBLE_CONSOLE_LINES)
        } else if d.eq_ignore_ascii_case("page_down") || d.eq_ignore_ascii_case("pagedown") {
            (self.console_scroll + VISIBLE_CONSOLE_LINES).min(max_s)
        } else if d.eq_ignore_ascii_case("top")
            || d.eq_ignore_ascii_case("home")
            || d.eq_ignore_ascii_case("start")
            || d.eq_ignore_ascii_case("min")
        {
            0
        } else if d.eq_ignore_ascii_case("bottom")
            || d.eq_ignore_ascii_case("end")
            || d.eq_ignore_ascii_case("max")
        {
            max_s
        } else if let Some(val) =
            parse_adjust_delta(d, self.console_scroll as i32, 5, 0, max_s as i32)
        {
            val as usize
        } else {
            let ts = self.now_ms();
            self.sem_log
                .log_error(ts, NID_APP_CTL, "scroll.console", d, "invalid scroll direction");
            return false;
        };
        let nid = if next < self.console_scroll {
            NODE_BTN_CON_UP
        } else {
            NODE_BTN_CON_DOWN
        };
        self.console_scroll = next;
        let ts = self.now_ms();
        let detail = format!("dir={d} offset={}/{}", self.console_scroll, max_s);
        if actor == LogActor::Human {
            self.sem_log.log_human(ts, nid, "scroll", "console", &detail);
        }
        true
    }

    pub fn select_key_by_name_or_idx(&mut self, query: &str, actor: LogActor) -> bool {
        let q = query.trim();
        let ts = self.now_ms();
        if q.is_empty() {
            self.sem_log
                .log_error(ts, NID_APP_CTL, "key.select", "", "missing key name or index");
            return false;
        }
        let found = self
            .key_rows
            .iter()
            .position(|r| r.key == q)
            .or_else(|| q.parse::<usize>().ok().filter(|&i| i < self.key_rows.len()));
        let Some(pos) = found else {
            self.set_status(StatusTone::Warn, format!("Key not found: '{q}'"));
            self.sem_log
                .log_error(ts, NID_APP_CTL, "key.select", q, "key not found");
            return false;
        };
        self.selected_key_idx = pos;
        if pos < self.key_scroll {
            self.key_scroll = pos;
        } else if pos >= self.key_scroll + VISIBLE_KEYS {
            self.key_scroll = pos + 1 - VISIBLE_KEYS;
        }
        self.focus = FocusTarget::KeyList;
        let kname = self.key_rows[pos].key.clone();
        self.set_status(StatusTone::Info, format!("Selected key '{kname}' (#{pos})"));
        if actor == LogActor::Human {
            let vis = pos.saturating_sub(self.key_scroll);
            self.sem_log.log_human(
                ts,
                NODE_DYNAMIC_BASE + vis as u32,
                "key.select",
                &kname,
                &format!("idx={pos}"),
            );
        } else {
            self.sem_log
                .log_state(ts, "key.select", &kname, &format!("idx={pos}"));
        }
        true
    }

    pub fn apply_preset(&mut self, idx: usize) {
        self.apply_preset_with_actor(idx, LogActor::App);
    }

    pub fn apply_preset_with_actor(&mut self, idx: usize, actor: LogActor) {
        let Some((name, cmd)) = CMD_PRESETS.get(idx) else {
            let ts = self.now_ms();
            self.sem_log.log_error(
                ts,
                NID_APP_CTL,
                "preset",
                &format!("{idx}"),
                "preset index out of range (0..4)",
            );
            return;
        };
        if actor == LogActor::Human {
            let ts = self.now_ms();
            self.sem_log.log_human(
                ts,
                NODE_PRESET_BASE + idx as u32,
                "preset.run",
                name,
                &format!("preset #{idx}"),
            );
        }
        self.cmd_input = String::from(*cmd);
        self.tab = ViewTab::RespConsole;
        self.focus = FocusTarget::CmdInput;
        let _ = self.exec_resp_command(cmd, actor);
        self.set_status(StatusTone::Ok, format!("Ran preset: {name}"));
    }

    pub fn add_quick_key(&mut self) {
        self.add_quick_key_with_actor(LogActor::App);
    }

    pub fn add_quick_key_with_actor(&mut self, actor: LogActor) {
        let n = self.added_counter;
        self.added_counter = self.added_counter.saturating_add(1);
        let key = format!("note:item:{n}");
        let val = format!("created-in-keyflux-db{}-#{n}", self.active_db);
        let _ = self.server.exec_single(
            1,
            vec![
                b"SET".to_vec(),
                key.as_bytes().to_vec(),
                val.as_bytes().to_vec(),
                b"EX".to_vec(),
                b"300".to_vec(),
            ],
        );
        self.refresh_keys();
        if let Some(pos) = self.key_rows.iter().position(|r| r.key == key) {
            self.selected_key_idx = pos;
            if pos < self.key_scroll {
                self.key_scroll = pos;
            } else if pos >= self.key_scroll + VISIBLE_KEYS {
                self.key_scroll = pos + 1 - VISIBLE_KEYS;
            }
        }
        self.set_status(StatusTone::Ok, format!("Created key '{key}' (TTL 300s)"));
        let ts = self.now_ms();
        if actor == LogActor::Human {
            self.sem_log
                .log_human(ts, NODE_BTN_ADD_KEY, "key.add", &key, "TTL 300s");
        }
        self.sem_log.log_cmd(
            ts,
            actor,
            0,
            "resp.exec",
            "SET",
            &format!("SET {key} {val} EX 300"),
        );
    }

    pub fn add_key_custom_or_quick(&mut self, args: &str, actor: LogActor) -> bool {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            self.add_quick_key_with_actor(actor);
            return true;
        }
        let (key, val) = app_semantic::parse_command_line(trimmed);
        if key.is_empty() {
            self.add_quick_key_with_actor(actor);
            return true;
        }
        let v = if val.is_empty() { "1" } else { val };
        let argv = vec![
            b"SET".to_vec(),
            key.as_bytes().to_vec(),
            v.as_bytes().to_vec(),
        ];
        let (log_target, log_detail, is_sensitive) = redact_resp_argv_for_log(&argv);
        let _ = self.server.exec_single(1, argv);
        self.refresh_keys();
        if let Some(pos) = self.key_rows.iter().position(|r| r.key == key) {
            self.selected_key_idx = pos;
            if pos < self.key_scroll {
                self.key_scroll = pos;
            } else if pos >= self.key_scroll + VISIBLE_KEYS {
                self.key_scroll = pos + 1 - VISIBLE_KEYS;
            }
        }
        self.set_status(StatusTone::Ok, format!("Created key '{key}'"));
        let ts = self.now_ms();
        if is_sensitive {
            self.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Cmd,
                LogLevel::Action,
                actor,
                true,
                false,
                "resp.exec",
                &log_target,
                "[REDACTED]",
            );
        } else {
            self.sem_log
                .log_cmd(ts, actor, 0, "resp.exec", &log_target, &log_detail);
        }
        true
    }

    pub fn expire_selected_key_60s(&mut self) {
        let _ = self.expire_key_secs(None, 60, LogActor::App);
    }

    pub fn expire_key_secs(&mut self, key_opt: Option<&str>, secs: u64, actor: LogActor) -> bool {
        let ts = self.now_ms();
        if secs == 0 {
            self.set_status(StatusTone::Warn, "TTL seconds must be > 0.");
            self.sem_log
                .log_error(ts, NODE_BTN_EXPIRE_60, "key.expire", "", "TTL must be > 0");
            return false;
        }
        let Some(k) = key_opt
            .map(String::from)
            .or_else(|| self.selected_key_name().map(String::from))
        else {
            self.set_status(StatusTone::Warn, "No key selected for EXPIRE.");
            self.sem_log
                .log_error(ts, NODE_BTN_EXPIRE_60, "key.expire", "", "no key selected");
            return false;
        };
        let sec_s = format!("{secs}");
        let rep = self.server.exec_single(
            1,
            vec![
                b"EXPIRE".to_vec(),
                k.as_bytes().to_vec(),
                sec_s.as_bytes().to_vec(),
            ],
        );
        self.refresh_keys();
        if actor == LogActor::Human {
            self.sem_log.log_human(
                ts,
                NODE_BTN_EXPIRE_60,
                "key.expire",
                &k,
                &format!("ttl={secs}s"),
            );
        }
        self.sem_log.log_cmd(
            ts,
            actor,
            0,
            "resp.exec",
            "EXPIRE",
            &format!("EXPIRE {k} {secs}"),
        );
        if rep == crate::resp::RespValue::Integer(1) {
            self.set_status(StatusTone::Ok, format!("Set TTL {secs}s on '{k}'"));
            true
        } else {
            self.set_status(StatusTone::Warn, format!("Key '{k}' not found for EXPIRE"));
            self.sem_log
                .log_error(ts, NODE_BTN_EXPIRE_60, "key.expire", &k, "key not found");
            false
        }
    }

    pub fn persist_selected_key(&mut self) {
        let _ = self.persist_key_opt(None, LogActor::App);
    }

    pub fn persist_key_opt(&mut self, key_opt: Option<&str>, actor: LogActor) -> bool {
        let ts = self.now_ms();
        let Some(k) = key_opt
            .map(String::from)
            .or_else(|| self.selected_key_name().map(String::from))
        else {
            self.set_status(StatusTone::Warn, "No key selected for PERSIST.");
            self.sem_log
                .log_error(ts, NODE_BTN_PERSIST_KEY, "key.persist", "", "no key selected");
            return false;
        };
        let _ = self
            .server
            .exec_single(1, vec![b"PERSIST".to_vec(), k.as_bytes().to_vec()]);
        self.refresh_keys();
        self.set_status(StatusTone::Ok, format!("Removed TTL (PERSIST) on '{k}'"));
        if actor == LogActor::Human {
            self.sem_log
                .log_human(ts, NODE_BTN_PERSIST_KEY, "key.persist", &k, "PERSIST");
        }
        self.sem_log.log_cmd(
            ts,
            actor,
            0,
            "resp.exec",
            "PERSIST",
            &format!("PERSIST {k}"),
        );
        true
    }

    pub fn delete_selected_key(&mut self) {
        let _ = self.delete_key_opt(None, LogActor::App);
    }

    pub fn delete_key_opt(&mut self, key_opt: Option<&str>, actor: LogActor) -> bool {
        let ts = self.now_ms();
        let Some(k) = key_opt
            .map(String::from)
            .or_else(|| self.selected_key_name().map(String::from))
        else {
            self.set_status(StatusTone::Warn, "No key selected for DEL.");
            self.sem_log
                .log_error(ts, NODE_BTN_DELETE_KEY, "key.delete", "", "no key selected");
            return false;
        };
        let rep = self
            .server
            .exec_single(1, vec![b"DEL".to_vec(), k.as_bytes().to_vec()]);
        self.refresh_keys();
        if actor == LogActor::Human {
            self.sem_log
                .log_human(ts, NODE_BTN_DELETE_KEY, "key.delete", &k, "DEL");
        }
        self.sem_log
            .log_cmd(ts, actor, 0, "resp.exec", "DEL", &format!("DEL {k}"));
        if rep == crate::resp::RespValue::Integer(1) {
            self.set_status(StatusTone::Warn, format!("Deleted key '{k}'"));
            true
        } else {
            self.set_status(StatusTone::Warn, format!("Key '{k}' not found for DEL"));
            self.sem_log
                .log_error(ts, NODE_BTN_DELETE_KEY, "key.delete", &k, "key not found");
            false
        }
    }

    pub fn publish_sample_event(&mut self) {
        self.publish_sample_event_with_actor(LogActor::App);
    }

    pub fn publish_sample_event_with_actor(&mut self, actor: LogActor) {
        let seq = self.pubsub_seq;
        self.pubsub_seq = self.pubsub_seq.saturating_add(1);
        let msg = format!("event#{seq}: worker_heartbeat_ok");
        let ch = self.pubsub_channel.clone();
        self.publish_to_channel(&ch, &msg, actor);
    }

    pub fn publish_to_channel(&mut self, channel: &str, msg: &str, actor: LogActor) {
        let argv = vec![
            b"PUBLISH".to_vec(),
            channel.as_bytes().to_vec(),
            msg.as_bytes().to_vec(),
        ];
        let (log_target, log_detail, is_sensitive) = redact_resp_argv_for_log(&argv);
        let rep = self.server.exec_single(1, argv);
        let pretty = rep.format_pretty();
        self.set_status(StatusTone::Ok, format!("PUBLISH {channel} -> {pretty}"));
        let ts = self.now_ms();
        if actor == LogActor::Human {
            self.sem_log.log_human(
                ts,
                NODE_BTN_PS_PUBLISH,
                "pubsub.publish",
                channel,
                if is_sensitive { "[REDACTED]" } else { msg },
            );
        }
        if is_sensitive {
            self.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Cmd,
                LogLevel::Action,
                actor,
                true,
                false,
                "resp.exec",
                &log_target,
                "[REDACTED]",
            );
        } else {
            self.sem_log
                .log_cmd(ts, actor, 0, "resp.exec", &log_target, &log_detail);
        }
    }

    pub fn toggle_local_subscriber(&mut self) {
        self.toggle_local_subscriber_with_actor(LogActor::App);
    }

    pub fn toggle_local_subscriber_with_actor(&mut self, actor: LogActor) {
        let Some(cid) = self.local_sub_cid else {
            return;
        };
        let ts = self.now_ms();
        let ch = self.pubsub_channel.clone();
        if self.local_sub_active {
            let _ = self.server.exec_single(
                cid,
                vec![b"UNSUBSCRIBE".to_vec(), ch.as_bytes().to_vec()],
            );
            self.local_sub_active = false;
            self.set_status(
                StatusTone::Info,
                format!("Unsubscribed studio listener from '{ch}'"),
            );
            if actor == LogActor::Human {
                self.sem_log.log_human(
                    ts,
                    NODE_BTN_PS_SUB_TOGGLE,
                    "pubsub.toggle",
                    &ch,
                    "unsubscribed",
                );
            }
            self.sem_log.log_cmd(
                ts,
                actor,
                0,
                "resp.exec",
                "UNSUBSCRIBE",
                &format!("UNSUBSCRIBE {ch}"),
            );
        } else {
            let _ = self.server.exec_single(
                cid,
                vec![b"SUBSCRIBE".to_vec(), ch.as_bytes().to_vec()],
            );
            self.local_sub_active = true;
            self.set_status(
                StatusTone::Ok,
                format!("Subscribed studio listener to '{ch}'"),
            );
            if actor == LogActor::Human {
                self.sem_log.log_human(
                    ts,
                    NODE_BTN_PS_SUB_TOGGLE,
                    "pubsub.toggle",
                    &ch,
                    "subscribed",
                );
            }
            self.sem_log.log_cmd(
                ts,
                actor,
                0,
                "resp.exec",
                "SUBSCRIBE",
                &format!("SUBSCRIBE {ch}"),
            );
        }
    }

    pub fn stream_add_sample(&mut self) {
        self.stream_add_sample_with_actor(LogActor::App);
    }

    pub fn stream_add_sample_with_actor(&mut self, actor: LogActor) {
        let seq = self.pubsub_seq;
        self.pubsub_seq = self.pubsub_seq.saturating_add(1);
        let argv = vec![
            b"XADD".to_vec(),
            b"stream:agent_events".to_vec(),
            b"*".to_vec(),
            b"agent".to_vec(),
            format!("worker-{seq}").into_bytes(),
            b"task".to_vec(),
            b"run_job".to_vec(),
            b"status".to_vec(),
            b"queued".to_vec(),
        ];
        let rep = self.server.exec_single(1, argv);
        self.refresh_keys();
        let pretty = rep.format_pretty();
        self.set_status(StatusTone::Ok, format!("XADD stream:agent_events -> {pretty}"));
        let ts = self.now_ms();
        if actor == LogActor::Human {
            self.sem_log
                .log_human(ts, NODE_BTN_STRM_ADD, "stream.add", "stream:agent_events", &pretty);
        }
        self.sem_log.log_cmd(
            ts,
            actor,
            0,
            "resp.exec",
            "XADD",
            &format!("XADD stream:agent_events * agent worker-{seq} -> {pretty}"),
        );
    }

    pub fn stream_add_with_args(&mut self, raw_args: &str, actor: LogActor) -> bool {
        let trimmed = raw_args.trim();
        if trimmed.is_empty() {
            self.stream_add_sample_with_actor(actor);
            return true;
        }
        let tokens: Vec<Vec<u8>> = trimmed
            .split_whitespace()
            .map(|t| t.as_bytes().to_vec())
            .collect();
        if tokens.len() < 2 || tokens.len() % 2 != 0 {
            let ts = self.now_ms();
            self.set_status(StatusTone::Warn, "stream.add requires field value pairs.");
            self.sem_log.log_error(
                ts,
                NODE_BTN_STRM_ADD,
                "stream.add",
                "stream:agent_events",
                "odd or missing field/value pairs",
            );
            return false;
        }
        let mut argv = vec![
            b"XADD".to_vec(),
            b"stream:agent_events".to_vec(),
            b"*".to_vec(),
        ];
        argv.extend(tokens);
        let (log_target, log_detail, is_sensitive) = redact_resp_argv_for_log(&argv);
        let rep = self.server.exec_single(1, argv);
        self.refresh_keys();
        let pretty = rep.format_pretty();
        self.set_status(StatusTone::Ok, format!("XADD stream:agent_events -> {pretty}"));
        let ts = self.now_ms();
        if is_sensitive {
            self.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Cmd,
                LogLevel::Action,
                actor,
                true,
                false,
                "resp.exec",
                &log_target,
                "[REDACTED]",
            );
        } else {
            self.sem_log
                .log_cmd(ts, actor, 0, "resp.exec", &log_target, &log_detail);
        }
        !rep.is_error()
    }

    pub fn stream_read_group_next(&mut self) {
        self.stream_read_group_next_with_actor(LogActor::App);
    }

    pub fn stream_read_group_next_with_actor(&mut self, actor: LogActor) {
        // Ensure group exists if user flushed DB
        let _ = self.server.exec_single(
            1,
            vec![
                b"XGROUP".to_vec(),
                b"CREATE".to_vec(),
                b"stream:agent_events".to_vec(),
                b"workers".to_vec(),
                b"0-0".to_vec(),
                b"MKSTREAM".to_vec(),
            ],
        );
        let rep = self.server.exec_single(
            1,
            vec![
                b"XREADGROUP".to_vec(),
                b"GROUP".to_vec(),
                b"workers".to_vec(),
                b"worker-1".to_vec(),
                b"COUNT".to_vec(),
                b"1".to_vec(),
                b"STREAMS".to_vec(),
                b"stream:agent_events".to_vec(),
                b">".to_vec(),
            ],
        );
        self.refresh_keys();
        let pretty = rep.format_pretty();
        let first = pretty.lines().next().unwrap_or("(nil)");
        self.set_status(
            StatusTone::Ok,
            format!("XREADGROUP workers/worker-1 -> {first}"),
        );
        let ts = self.now_ms();
        if actor == LogActor::Human {
            self.sem_log
                .log_human(ts, NODE_BTN_STRM_READ, "stream.read", "workers", first);
        }
        self.sem_log.log_cmd(
            ts,
            actor,
            0,
            "resp.exec",
            "XREADGROUP",
            &format!("XREADGROUP workers/worker-1 -> {first}"),
        );
    }

    pub fn stream_ack_first_pending(&mut self) {
        let _ = self.stream_ack_opt(None, LogActor::App);
    }

    pub fn stream_ack_opt(&mut self, entry_id: Option<&str>, actor: LogActor) -> bool {
        let id_str = if let Some(explicit) = entry_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(String::from(explicit))
        } else {
            self.server.ks.dbs[0]
                .entries
                .get(b"stream:agent_events".as_slice())
                .and_then(|e| match &e.value {
                    Value::Stream(st) => st
                        .groups
                        .get("workers")
                        .and_then(|g| g.pending.keys().next().copied()),
                    _ => None,
                })
                .map(|pid| pid.format_id())
        };
        let ts = self.now_ms();
        if let Some(id_s) = id_str {
            let rep = self.server.exec_single(
                1,
                vec![
                    b"XACK".to_vec(),
                    b"stream:agent_events".to_vec(),
                    b"workers".to_vec(),
                    id_s.as_bytes().to_vec(),
                ],
            );
            self.refresh_keys();
            let pretty = rep.format_pretty();
            self.set_status(StatusTone::Ok, format!("XACK {id_s} -> {pretty}"));
            if actor == LogActor::Human {
                self.sem_log
                    .log_human(ts, NODE_BTN_STRM_ACK, "stream.ack", &id_s, &pretty);
            }
            self.sem_log.log_cmd(
                ts,
                actor,
                0,
                "resp.exec",
                "XACK",
                &format!("XACK stream:agent_events workers {id_s} -> {pretty}"),
            );
            true
        } else {
            self.set_status(
                StatusTone::Info,
                "No pending entries in 'workers' group to XACK.",
            );
            if actor == LogActor::Human {
                self.sem_log.log_human(
                    ts,
                    NODE_BTN_STRM_ACK,
                    "stream.ack",
                    "workers",
                    "no pending entries",
                );
            }
            true
        }
    }

    pub fn start_tcp_server(&mut self, port: Option<u16>, actor: LogActor) {
        if let Some(p) = port {
            self.tcp_port = p;
            self.tcp_bind_addr = format!("127.0.0.1:{p}");
        }
        let target_port = self.tcp_port;
        self.pending_effect = Some(AppEffect::StartServer(target_port));
        self.set_status(
            StatusTone::Info,
            format!("Starting TCP :{target_port} RESP2/RESP3 server..."),
        );
        let ts = self.now_ms();
        let bind = self.tcp_bind_addr.clone();
        if actor == LogActor::Human {
            self.sem_log
                .log_human(ts, NODE_BTN_SRV_START_STOP, "server.start", &bind, "start");
        }
        self.sem_log
            .log_net(ts, "server.start_req", &bind, "queued TCP listener start");
    }

    pub fn stop_tcp_server(&mut self, actor: LogActor) {
        self.pending_effect = Some(AppEffect::StopServer);
        self.set_status(StatusTone::Info, "Stopping TCP :6379 RESP2/RESP3 server...");
        let ts = self.now_ms();
        let bind = self.tcp_bind_addr.clone();
        if actor == LogActor::Human {
            self.sem_log
                .log_human(ts, NODE_BTN_SRV_START_STOP, "server.stop", &bind, "stop");
        }
        self.sem_log
            .log_net(ts, "server.stop_req", &bind, "queued TCP listener stop");
    }

    pub fn toggle_tcp_server(&mut self) {
        self.toggle_tcp_server_with_actor(LogActor::App);
    }

    pub fn toggle_tcp_server_with_actor(&mut self, actor: LogActor) {
        if self.tcp_running {
            self.stop_tcp_server(actor);
        } else {
            self.start_tcp_server(None, actor);
        }
    }

    pub fn request_tcp_selftest(&mut self, actor: LogActor) {
        self.pending_effect = Some(AppEffect::RunTcpSelfTest);
        self.set_status(
            StatusTone::Info,
            "Queued live loopback TCP :6379 RESP2/RESP3 self-test.",
        );
        let ts = self.now_ms();
        let bind = self.tcp_bind_addr.clone();
        if actor == LogActor::Human {
            self.sem_log.log_human(
                ts,
                NODE_BTN_SRV_SELFTEST,
                "server.selftest",
                &bind,
                "run loopback probe",
            );
        }
        self.sem_log
            .log_net(ts, "server.selftest_req", &bind, "queued loopback test");
    }

    pub fn request_save_snapshot(&mut self, actor: LogActor) {
        self.pending_effect = Some(AppEffect::SaveSnapshot);
        self.set_status(
            StatusTone::Info,
            format!("Queued KFSNAP01 binary snapshot -> {SNAP_PATH}"),
        );
        let ts = self.now_ms();
        if actor == LogActor::Human {
            self.sem_log
                .log_human(ts, NODE_BTN_SAVE_SNAP, "persist.save", SNAP_PATH, "SAVE");
        }
        self.sem_log
            .log_file(ts, actor, "persist.save_req", SNAP_PATH, "queued KFSNAP01");
    }

    pub fn request_rewrite_aof(&mut self, actor: LogActor) {
        self.pending_effect = Some(AppEffect::RewriteAof);
        self.set_status(
            StatusTone::Info,
            format!("Queued BGREWRITEAOF compaction -> {AOF_PATH}"),
        );
        let ts = self.now_ms();
        if actor == LogActor::Human {
            self.sem_log.log_human(
                ts,
                NODE_BTN_REWRITE_AOF,
                "persist.rewrite",
                AOF_PATH,
                "BGREWRITEAOF",
            );
        }
        self.sem_log
            .log_file(ts, actor, "persist.rewrite_req", AOF_PATH, "queued BGREWRITEAOF");
    }

    pub fn reseed_starter_data(&mut self) {
        self.reseed_starter_data_with_actor(LogActor::App);
    }

    pub fn reseed_starter_data_with_actor(&mut self, actor: LogActor) {
        self.server.ks.seed_starter_workspace();
        self.server.aof_buf = crate::persist::generate_aof_rewrite(&self.server.ks);
        self.active_db = 0;
        self.refresh_keys();
        self.set_status(
            StatusTone::Ok,
            "Reseeded starter workspace (10 keys in DB0 + 1 in DB1).",
        );
        let ts = self.now_ms();
        if actor == LogActor::Human {
            self.sem_log.log_human(
                ts,
                NODE_BTN_PER_RESEED,
                "persist.reseed",
                "starter",
                "10 keys DB0 + 1 DB1",
            );
        }
        self.sem_log.log_file(
            ts,
            actor,
            "persist.reseed",
            AOF_PATH,
            "reseeded starter workspace",
        );
    }

    pub fn flush_active_db(&mut self) {
        self.flush_active_db_with_actor(LogActor::App);
    }

    pub fn flush_active_db_with_actor(&mut self, actor: LogActor) {
        let db = self.active_db;
        let _ = self.server.exec_single(1, vec![b"FLUSHDB".to_vec()]);
        self.refresh_keys();
        self.set_status(StatusTone::Warn, format!("Flushed all keys in DB {db}."));
        let ts = self.now_ms();
        let target = format!("db{db}");
        if actor == LogActor::Human {
            self.sem_log
                .log_human(ts, NODE_BTN_PER_FLUSH, "persist.flush", &target, "FLUSHDB");
        }
        self.sem_log
            .log_file(ts, actor, "persist.flush", &target, "FLUSHDB");
    }

    pub fn clear_active_view(&mut self, actor: LogActor) {
        let ts = self.now_ms();
        if self.tab == ViewTab::KeyExplorer {
            self.filter_pattern = String::from("*");
            self.type_filter = TypeFilter::All;
            self.refresh_keys();
            self.set_status(StatusTone::Info, "Cleared key filters.");
            if actor == LogActor::Human {
                self.sem_log
                    .log_human(ts, NODE_BTN_CLEAR, "clear", "filters", "reset to * / ALL");
            } else {
                self.sem_log
                    .log_state(ts, "clear", "filters", "reset to * / ALL");
            }
        } else {
            self.cmd_input.clear();
            self.set_status(StatusTone::Info, "Cleared command editor.");
            if actor == LogActor::Human {
                self.sem_log
                    .log_human(ts, NODE_BTN_CLEAR, "clear", "cmd_input", "cleared editor");
            } else {
                self.sem_log
                    .log_state(ts, "clear", "cmd_input", "cleared editor");
            }
        }
    }

    pub fn handle_hit(&mut self, hit: Hit) -> bool {
        self.handle_hit_with_actor(hit, LogActor::Human)
    }

    pub fn handle_hit_with_actor(&mut self, hit: Hit, actor: LogActor) -> bool {
        match hit {
            Hit::Tab(t) => self.set_tab_with_actor(t, actor),
            Hit::BtnRunCmd => {
                if self.tab != ViewTab::RespConsole {
                    self.tab = ViewTab::RespConsole;
                }
                self.run_console_cmd_with_actor(0, actor);
            }
            Hit::BtnAddKey => self.add_quick_key_with_actor(actor),
            Hit::BtnSaveSnap | Hit::BtnPersistSave => self.request_save_snapshot(actor),
            Hit::BtnRewriteAof | Hit::BtnPersistRewrite => self.request_rewrite_aof(actor),
            Hit::BtnToggleServer | Hit::BtnServerStartStop => {
                if actor == LogActor::Human && hit == Hit::BtnToggleServer {
                    let ts = self.now_ms();
                    let bind = self.tcp_bind_addr.clone();
                    self.sem_log.log_human(
                        ts,
                        NODE_BTN_TOGGLE_SRV,
                        "server.toggle",
                        &bind,
                        if self.tcp_running { "stop" } else { "start" },
                    );
                    if self.tcp_running {
                        self.stop_tcp_server(LogActor::App);
                    } else {
                        self.start_tcp_server(None, LogActor::App);
                    }
                } else {
                    self.toggle_tcp_server_with_actor(actor);
                }
            }
            Hit::BtnClear => self.clear_active_view(actor),
            Hit::DbPill(i) => self.select_db_with_actor(i, actor),
            Hit::TypeFilterPill(i) => {
                if let Some(&tf) = TypeFilter::ALL.get(i) {
                    self.set_type_filter_with_actor(tf, actor);
                }
            }
            Hit::PresetBtn(i) => self.apply_preset_with_actor(i, actor),
            Hit::FilterBox => {
                self.focus = FocusTarget::FilterInput;
                if actor == LogActor::Human {
                    let ts = self.now_ms();
                    self.sem_log
                        .log_human(ts, NODE_INPUT_FILTER, "focus", "filter_input", "focused");
                }
            }
            Hit::KeyRow(vis_i) => {
                let abs = self.key_scroll + vis_i;
                if abs < self.key_rows.len() {
                    self.selected_key_idx = abs;
                    self.focus = FocusTarget::KeyList;
                    let kname = self.key_rows[abs].key.clone();
                    if actor == LogActor::Human {
                        let ts = self.now_ms();
                        self.sem_log.log_human(
                            ts,
                            NODE_DYNAMIC_BASE + vis_i as u32,
                            "key.select",
                            &kname,
                            &format!("idx={abs}"),
                        );
                    }
                }
            }
            Hit::BtnKeysUp => {
                let _ = self.scroll_keys("up", actor);
            }
            Hit::BtnKeysDown => {
                let _ = self.scroll_keys("down", actor);
            }
            Hit::BtnExpire60 => {
                let _ = self.expire_key_secs(None, 60, actor);
            }
            Hit::BtnPersistKey => {
                let _ = self.persist_key_opt(None, actor);
            }
            Hit::BtnDeleteKey => {
                let _ = self.delete_key_opt(None, actor);
            }
            Hit::ConsoleInputBox => {
                self.focus = FocusTarget::CmdInput;
                if actor == LogActor::Human {
                    let ts = self.now_ms();
                    self.sem_log
                        .log_human(ts, NODE_INPUT_CMD, "focus", "cmd_input", "focused");
                }
            }
            Hit::BtnConsoleUp => {
                let _ = self.scroll_console("up", actor);
            }
            Hit::BtnConsoleDown => {
                let _ = self.scroll_console("down", actor);
            }
            Hit::BtnPublishSample => self.publish_sample_event_with_actor(actor),
            Hit::BtnSubToggle => self.toggle_local_subscriber_with_actor(actor),
            Hit::BtnStreamAdd => self.stream_add_sample_with_actor(actor),
            Hit::BtnStreamReadGroup => self.stream_read_group_next_with_actor(actor),
            Hit::BtnStreamAck => self.stream_ack_opt(None, actor).then_some(()).unwrap_or(()),
            Hit::BtnServerSelfTest => self.request_tcp_selftest(actor),
            Hit::BtnReseedSample => self.reseed_starter_data_with_actor(actor),
            Hit::BtnFlushDb => self.flush_active_db_with_actor(actor),
        }
        true
    }

    pub fn insert_text_char(&mut self, ch: char) {
        match self.focus {
            FocusTarget::CmdInput => {
                if self.cmd_input.len() + ch.len_utf8() <= CMD_MAX_BYTES {
                    self.cmd_input.push(ch);
                }
            }
            FocusTarget::FilterInput => {
                if ch != '\n' && self.filter_pattern.len() + ch.len_utf8() <= FILTER_MAX_BYTES {
                    if self.filter_pattern == "*" {
                        self.filter_pattern.clear();
                    }
                    self.filter_pattern.push(ch);
                    self.refresh_keys();
                }
            }
            FocusTarget::KeyList => {}
        }
    }

    pub fn backspace_text(&mut self) {
        match self.focus {
            FocusTarget::CmdInput => {
                self.cmd_input.pop();
            }
            FocusTarget::FilterInput => {
                self.filter_pattern.pop();
                if self.filter_pattern.is_empty() {
                    self.filter_pattern.push('*');
                }
                self.refresh_keys();
            }
            FocusTarget::KeyList => {}
        }
    }

    pub fn set_cmd_input(&mut self, s: &str) {
        self.cmd_input.clear();
        for ch in s.chars() {
            if self.cmd_input.len() + ch.len_utf8() > CMD_MAX_BYTES {
                break;
            }
            self.cmd_input.push(ch);
        }
    }

    pub fn stream_panel_summary(&self) -> (usize, usize, Vec<String>) {
        let Some(entry) = self.server.ks.dbs[0].entries.get(b"stream:agent_events".as_slice()) else {
            return (0, 0, vec![String::from("(stream:agent_events empty — click XADD Event)")]);
        };
        let Value::Stream(st) = &entry.value else {
            return (0, 0, vec![String::from("(not a stream)")]);
        };
        let pending_cnt = st
            .groups
            .get("workers")
            .map(|g| g.pending.len())
            .unwrap_or(0);
        let rows: Vec<String> = st
            .entries
            .iter()
            .rev()
            .take(6)
            .map(|e| {
                let pending_tag = st
                    .groups
                    .get("workers")
                    .is_some_and(|g| g.pending.contains_key(&e.id));
                let fs: Vec<String> = e
                    .fields
                    .iter()
                    .map(|(k, v)| {
                        format!(
                            "{}={}",
                            String::from_utf8_lossy(k),
                            String::from_utf8_lossy(v)
                        )
                    })
                    .collect();
                format!(
                    "{} [{}] {}",
                    e.id.format_id(),
                    if pending_tag { "PEL" } else { "OK" },
                    fs.join(" ")
                )
            })
            .collect();
        (st.entries.len(), pending_cnt, rows)
    }
}
