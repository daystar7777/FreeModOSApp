//! Pure state machine & application controller for KeyFlux Studio v1.0.0.
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

#![deny(clippy::float_arithmetic)]

use crate::{
    layout::{FocusTarget, Hit, Layout, TypeFilter, ViewTab, VISIBLE_CONSOLE_LINES, VISIBLE_KEYS, WIN_H, WIN_W},
    resp::split_console_commands,
    server::RedisServer,
    store::{format_bytes_human, format_ttl_human, match_glob, Value, ValueKind},
};
use alloc::{format, string::String, vec, vec::Vec};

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
            status_msg: boot_msg,
            pending_effect: None,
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
        st
    }

    pub fn set_status(&mut self, tone: StatusTone, msg: impl Into<String>) {
        self.status_tone = tone;
        self.status_msg = msg.into();
    }

    pub fn take_effect(&mut self) -> Option<AppEffect> {
        self.pending_effect.take()
    }

    pub fn set_tab(&mut self, tab: ViewTab) {
        self.tab = tab;
        if tab == ViewTab::RespConsole {
            self.focus = FocusTarget::CmdInput;
        } else if self.focus == FocusTarget::CmdInput {
            self.focus = FocusTarget::KeyList;
        }
        self.refresh_keys();
    }

    pub fn select_db(&mut self, db: usize) {
        if db >= 16 {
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
        self.set_status(
            StatusTone::Info,
            format!("Switched to DB {db} ({} key(s))", self.key_rows.len()),
        );
    }

    pub fn set_type_filter(&mut self, tf: TypeFilter) {
        self.type_filter = tf;
        self.key_scroll = 0;
        self.selected_key_idx = 0;
        self.refresh_keys();
    }

    pub fn set_filter_pattern(&mut self, pat: &str) {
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

    pub fn run_console_cmd(&mut self, elapsed_us: u64) {
        let src = String::from(self.cmd_input.trim());
        if src.is_empty() {
            self.set_status(StatusTone::Warn, "Command buffer is empty.");
            return;
        }
        let cmds = match split_console_commands(&src) {
            Ok(c) => c,
            Err(e) => {
                self.console_lines.push(format!("> {src}"));
                self.console_lines.push(format!("(error) {e}"));
                self.scroll_console_to_bottom();
                self.set_status(StatusTone::Error, e);
                return;
            }
        };
        let mut had_err = false;
        let mut last_summary = String::new();
        for argv in cmds {
            let cmd_txt = argv
                .iter()
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .collect::<Vec<_>>()
                .join(" ");
            self.console_lines.push(format!("db{}> {cmd_txt}", self.active_db));
            let rep = self.server.exec_single(1, argv);
            if rep.is_error() {
                had_err = true;
            }
            let pretty = rep.format_pretty();
            for line in pretty.lines() {
                self.console_lines.push(String::from(line));
            }
            last_summary = pretty.lines().next().unwrap_or("OK").into();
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
            self.pending_effect = Some(AppEffect::SaveSnapshot);
        } else if self.server.pending_aof_rewrite_request {
            self.server.pending_aof_rewrite_request = false;
            self.pending_effect = Some(AppEffect::RewriteAof);
        }

        self.exec_status = if elapsed_us > 0 {
            format!("{elapsed_us}us | {}k", self.server.ks.db_size_peek(self.active_db))
        } else {
            format!("OK | {}k", self.server.ks.db_size_peek(self.active_db))
        };
        if had_err {
            self.set_status(StatusTone::Error, last_summary);
        } else {
            self.set_status(StatusTone::Ok, format!("Executed -> {last_summary}"));
        }
    }

    fn scroll_console_to_bottom(&mut self) {
        self.console_scroll = self.console_lines.len().saturating_sub(VISIBLE_CONSOLE_LINES);
    }

    pub fn apply_preset(&mut self, idx: usize) {
        let Some((name, cmd)) = CMD_PRESETS.get(idx) else {
            return;
        };
        self.cmd_input = String::from(*cmd);
        self.tab = ViewTab::RespConsole;
        self.focus = FocusTarget::CmdInput;
        self.run_console_cmd(0);
        self.set_status(StatusTone::Ok, format!("Ran preset: {name}"));
    }

    pub fn add_quick_key(&mut self) {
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
            if pos >= self.key_scroll + VISIBLE_KEYS {
                self.key_scroll = pos + 1 - VISIBLE_KEYS;
            }
        }
        self.set_status(StatusTone::Ok, format!("Created key '{key}' (TTL 300s)"));
    }

    pub fn expire_selected_key_60s(&mut self) {
        let Some(k) = self.selected_key_name().map(String::from) else {
            return;
        };
        let _ = self.server.exec_single(
            1,
            vec![b"EXPIRE".to_vec(), k.as_bytes().to_vec(), b"60".to_vec()],
        );
        self.refresh_keys();
        self.set_status(StatusTone::Ok, format!("Set TTL 60s on '{k}'"));
    }

    pub fn persist_selected_key(&mut self) {
        let Some(k) = self.selected_key_name().map(String::from) else {
            return;
        };
        let _ = self
            .server
            .exec_single(1, vec![b"PERSIST".to_vec(), k.as_bytes().to_vec()]);
        self.refresh_keys();
        self.set_status(StatusTone::Ok, format!("Removed TTL (PERSIST) on '{k}'"));
    }

    pub fn delete_selected_key(&mut self) {
        let Some(k) = self.selected_key_name().map(String::from) else {
            return;
        };
        let _ = self
            .server
            .exec_single(1, vec![b"DEL".to_vec(), k.as_bytes().to_vec()]);
        self.refresh_keys();
        self.set_status(StatusTone::Warn, format!("Deleted key '{k}'"));
    }

    pub fn publish_sample_event(&mut self) {
        let seq = self.pubsub_seq;
        self.pubsub_seq = self.pubsub_seq.saturating_add(1);
        let msg = format!("event#{seq}: worker_heartbeat_ok");
        let rep = self.server.exec_single(
            1,
            vec![
                b"PUBLISH".to_vec(),
                self.pubsub_channel.as_bytes().to_vec(),
                msg.as_bytes().to_vec(),
            ],
        );
        self.set_status(
            StatusTone::Ok,
            format!("PUBLISH {} -> {}", self.pubsub_channel, rep.format_pretty()),
        );
    }

    pub fn toggle_local_subscriber(&mut self) {
        let Some(cid) = self.local_sub_cid else {
            return;
        };
        if self.local_sub_active {
            let _ = self.server.exec_single(
                cid,
                vec![b"UNSUBSCRIBE".to_vec(), self.pubsub_channel.as_bytes().to_vec()],
            );
            self.local_sub_active = false;
            self.set_status(
                StatusTone::Info,
                format!("Unsubscribed studio listener from '{}'", self.pubsub_channel),
            );
        } else {
            let _ = self.server.exec_single(
                cid,
                vec![b"SUBSCRIBE".to_vec(), self.pubsub_channel.as_bytes().to_vec()],
            );
            self.local_sub_active = true;
            self.set_status(
                StatusTone::Ok,
                format!("Subscribed studio listener to '{}'", self.pubsub_channel),
            );
        }
    }

    pub fn stream_add_sample(&mut self) {
        let seq = self.pubsub_seq;
        self.pubsub_seq = self.pubsub_seq.saturating_add(1);
        let rep = self.server.exec_single(
            1,
            vec![
                b"XADD".to_vec(),
                b"stream:agent_events".to_vec(),
                b"*".to_vec(),
                b"agent".to_vec(),
                format!("worker-{seq}").into_bytes(),
                b"task".to_vec(),
                b"run_job".to_vec(),
                b"status".to_vec(),
                b"queued".to_vec(),
            ],
        );
        self.refresh_keys();
        self.set_status(
            StatusTone::Ok,
            format!("XADD stream:agent_events -> {}", rep.format_pretty()),
        );
    }

    pub fn stream_read_group_next(&mut self) {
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
        self.set_status(
            StatusTone::Ok,
            format!(
                "XREADGROUP workers/worker-1 -> {}",
                rep.format_pretty().lines().next().unwrap_or("(nil)")
            ),
        );
    }

    pub fn stream_ack_first_pending(&mut self) {
        let first_pending = self
            .server
            .ks
            .dbs[0]
            .entries
            .get(b"stream:agent_events".as_slice())
            .and_then(|e| match &e.value {
                Value::Stream(st) => st
                    .groups
                    .get("workers")
                    .and_then(|g| g.pending.keys().next().copied()),
                _ => None,
            });
        if let Some(pid) = first_pending {
            let id_s = pid.format_id();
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
            self.set_status(
                StatusTone::Ok,
                format!("XACK {id_s} -> {}", rep.format_pretty()),
            );
        } else {
            self.set_status(StatusTone::Info, "No pending entries in 'workers' group to XACK.");
        }
    }

    pub fn toggle_tcp_server(&mut self) {
        if self.tcp_running {
            self.pending_effect = Some(AppEffect::StopServer);
        } else {
            self.pending_effect = Some(AppEffect::StartServer(self.tcp_port));
        }
    }

    pub fn reseed_starter_data(&mut self) {
        self.server.ks.seed_starter_workspace();
        self.server.aof_buf = crate::persist::generate_aof_rewrite(&self.server.ks);
        self.active_db = 0;
        self.refresh_keys();
        self.set_status(StatusTone::Ok, "Reseeded starter workspace (10 keys in DB0 + 1 in DB1).");
    }

    pub fn flush_active_db(&mut self) {
        let _ = self.server.exec_single(1, vec![b"FLUSHDB".to_vec()]);
        self.refresh_keys();
        self.set_status(StatusTone::Warn, format!("Flushed all keys in DB {}.", self.active_db));
    }

    pub fn handle_hit(&mut self, hit: Hit) -> bool {
        match hit {
            Hit::Tab(t) => self.set_tab(t),
            Hit::BtnRunCmd => {
                if self.tab != ViewTab::RespConsole {
                    self.tab = ViewTab::RespConsole;
                }
                self.run_console_cmd(0);
            }
            Hit::BtnAddKey => self.add_quick_key(),
            Hit::BtnSaveSnap | Hit::BtnPersistSave => {
                self.pending_effect = Some(AppEffect::SaveSnapshot);
            }
            Hit::BtnRewriteAof | Hit::BtnPersistRewrite => {
                self.pending_effect = Some(AppEffect::RewriteAof);
            }
            Hit::BtnToggleServer | Hit::BtnServerStartStop => self.toggle_tcp_server(),
            Hit::BtnClear => {
                if self.tab == ViewTab::KeyExplorer {
                    self.filter_pattern = String::from("*");
                    self.type_filter = TypeFilter::All;
                    self.refresh_keys();
                    self.set_status(StatusTone::Info, "Cleared key filters.");
                } else {
                    self.cmd_input.clear();
                    self.set_status(StatusTone::Info, "Cleared command editor.");
                }
            }
            Hit::DbPill(i) => self.select_db(i),
            Hit::TypeFilterPill(i) => {
                if let Some(&tf) = TypeFilter::ALL.get(i) {
                    self.set_type_filter(tf);
                }
            }
            Hit::PresetBtn(i) => self.apply_preset(i),
            Hit::FilterBox => {
                self.focus = FocusTarget::FilterInput;
            }
            Hit::KeyRow(vis_i) => {
                let abs = self.key_scroll + vis_i;
                if abs < self.key_rows.len() {
                    self.selected_key_idx = abs;
                    self.focus = FocusTarget::KeyList;
                }
            }
            Hit::BtnKeysUp => {
                self.key_scroll = self.key_scroll.saturating_sub(4);
            }
            Hit::BtnKeysDown => {
                let max_s = self.key_rows.len().saturating_sub(VISIBLE_KEYS);
                self.key_scroll = (self.key_scroll + 4).min(max_s);
            }
            Hit::BtnExpire60 => self.expire_selected_key_60s(),
            Hit::BtnPersistKey => self.persist_selected_key(),
            Hit::BtnDeleteKey => self.delete_selected_key(),
            Hit::ConsoleInputBox => {
                self.focus = FocusTarget::CmdInput;
            }
            Hit::BtnConsoleUp => {
                self.console_scroll = self.console_scroll.saturating_sub(5);
            }
            Hit::BtnConsoleDown => {
                let max_s = self.console_lines.len().saturating_sub(VISIBLE_CONSOLE_LINES);
                self.console_scroll = (self.console_scroll + 5).min(max_s);
            }
            Hit::BtnPublishSample => self.publish_sample_event(),
            Hit::BtnSubToggle => self.toggle_local_subscriber(),
            Hit::BtnStreamAdd => self.stream_add_sample(),
            Hit::BtnStreamReadGroup => self.stream_read_group_next(),
            Hit::BtnStreamAck => self.stream_ack_first_pending(),
            Hit::BtnServerSelfTest => {
                self.pending_effect = Some(AppEffect::RunTcpSelfTest);
            }
            Hit::BtnReseedSample => self.reseed_starter_data(),
            Hit::BtnFlushDb => self.flush_active_db(),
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
