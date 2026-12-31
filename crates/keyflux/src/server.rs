//! Complete Redis-compatible server engine (`RedisServer`) supporting ~100+ commands across
//! String, Hash, List, Set, Sorted Set, Stream (+ Consumer Groups), HyperLogLog, Bitmap,
//! Pub/Sub, `MULTI`/`EXEC`/`WATCH` transactions, Lua `EVAL`/`EVALSHA` scripting, TTL/LRU,
//! RESP2/RESP3 protocol negotiation, AOF logging, and CRC32C snapshots (`#![deny(clippy::float_arithmetic)]`).

#![deny(clippy::float_arithmetic)]

use crate::{
    bitmap::{self, BitOp, BitUnit},
    hll::HllRegisterSet,
    persist::{decode_snapshot, encode_snapshot, generate_aof_rewrite, parse_aof_commands},
    resp::{encode_command_vecs, escape_bytes_preview, pop_client_command, RespValue},
    script::{eval_lua_script, sha1_hex},
    store::{match_glob, Keyspace, StreamData, StreamEntry, StreamId, Value, NUM_DBS},
    zset::{format_score, parse_score, ScoreBound, ZAddOpts, ZSetData},
};
use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    format,
    string::String,
    vec,
    vec::Vec,
};

pub const MAX_CLIENTS: usize = 16;
pub const MAX_WIRE_LOG: usize = 96;
pub const MAX_PUBSUB_LOG: usize = 48;
pub const SERVER_VERSION: &str = "7.2.4-KeyFlux-1.0.0";

#[derive(Debug, Clone)]
pub struct MonitorEntry {
    pub client_id: u32,
    pub peer: String,
    pub db: usize,
    pub cmd_summary: String,
    pub is_error: bool,
}

#[derive(Debug, Clone)]
pub struct PubSubLogEntry {
    pub channel: String,
    pub payload: String,
    pub receivers: usize,
    pub ts_ms: u64,
}

#[derive(Debug, Clone)]
pub struct ClientSession {
    pub id: u32,
    pub name: String,
    pub peer: String,
    pub db: usize,
    pub resp3: bool,
    pub authenticated: bool,
    pub in_multi: bool,
    pub multi_queue: Vec<Vec<Vec<u8>>>,
    pub multi_syntax_err: bool,
    pub watched: Vec<(usize, Vec<u8>, u64)>,
    pub sub_channels: BTreeSet<String>,
    pub sub_patterns: BTreeSet<String>,
    pub monitoring: bool,
    pub rx_buf: Vec<u8>,
    pub tx_buf: Vec<u8>,
    pub closed: bool,
    pub cmds_run: u64,
    pub last_cmd: String,
}

impl ClientSession {
    pub fn new(id: u32, peer: String, authenticated: bool) -> Self {
        Self {
            id,
            name: String::new(),
            peer,
            db: 0,
            resp3: false,
            authenticated,
            in_multi: false,
            multi_queue: Vec::new(),
            multi_syntax_err: false,
            watched: Vec::new(),
            sub_channels: BTreeSet::new(),
            sub_patterns: BTreeSet::new(),
            monitoring: false,
            rx_buf: Vec::new(),
            tx_buf: Vec::new(),
            closed: false,
            cmds_run: 0,
            last_cmd: String::new(),
        }
    }

    pub fn is_subscribed(&self) -> bool {
        !self.sub_channels.is_empty() || !self.sub_patterns.is_empty()
    }

    pub fn subscription_count(&self) -> usize {
        self.sub_channels.len() + self.sub_patterns.len()
    }
}

pub struct RedisServer {
    pub ks: Keyspace,
    pub clients: Vec<ClientSession>,
    pub next_client_id: u32,
    pub scripts: BTreeMap<String, String>,
    pub password: Option<String>,
    pub aof_enabled: bool,
    pub aof_buf: Vec<u8>,
    pub aof_last_db: Option<usize>,
    pub aof_rewrites: u64,
    pub last_save_ms: u64,
    pub last_snap_crc: u32,
    pub total_commands: u64,
    pub total_connections: u64,
    pub wire_log: VecDeque<MonitorEntry>,
    pub pubsub_log: VecDeque<PubSubLogEntry>,
    pub dirty_persist: bool,
    pub pending_save_request: bool,
    pub pending_aof_rewrite_request: bool,
}

impl Default for RedisServer {
    fn default() -> Self {
        Self::new_empty()
    }
}

impl RedisServer {
    pub fn new_empty() -> Self {
        let mut srv = Self {
            ks: Keyspace::default(),
            clients: Vec::new(),
            next_client_id: 1,
            scripts: BTreeMap::new(),
            password: None,
            aof_enabled: true,
            aof_buf: Vec::new(),
            aof_last_db: None,
            aof_rewrites: 0,
            last_save_ms: 0,
            last_snap_crc: 0,
            total_commands: 0,
            total_connections: 0,
            wire_log: VecDeque::new(),
            pubsub_log: VecDeque::new(),
            dirty_persist: false,
            pending_save_request: false,
            pending_aof_rewrite_request: false,
        };
        // Local embedded session #1 for GUI / CLI
        let _ = srv.open_client(String::from("local:studio"));
        srv
    }

    pub fn starter() -> Self {
        let mut srv = Self::new_empty();
        srv.ks.seed_starter_workspace();
        srv.aof_buf = generate_aof_rewrite(&srv.ks);
        srv.dirty_persist = false;
        srv
    }

    pub fn open_client(&mut self, peer: String) -> Result<u32, String> {
        if self.clients.len() >= MAX_CLIENTS {
            return Err(String::from("ERR max number of clients reached"));
        }
        let id = self.next_client_id;
        self.next_client_id = self.next_client_id.saturating_add(1);
        let auth = self.password.is_none();
        self.clients.push(ClientSession::new(id, peer, auth));
        self.total_connections += 1;
        Ok(id)
    }

    pub fn close_client(&mut self, client_id: u32) {
        self.clients.retain(|c| c.id != client_id);
    }

    pub fn client_index(&self, client_id: u32) -> Option<usize> {
        self.clients.iter().position(|c| c.id == client_id)
    }

    pub fn client(&self, client_id: u32) -> Option<&ClientSession> {
        self.clients.iter().find(|c| c.id == client_id)
    }

    pub fn client_mut(&mut self, client_id: u32) -> Option<&mut ClientSession> {
        self.clients.iter_mut().find(|c| c.id == client_id)
    }

    /// Feed raw wire bytes received from TCP socket for `client_id`, execute all complete
    /// pipelined/inline commands, and queue encoded responses onto each client's `tx_buf`
    /// (including live Pub/Sub push messages onto OTHER subscribed clients!).
    pub fn feed_client_bytes(&mut self, client_id: u32, data: &[u8]) -> Vec<MonitorEntry> {
        let mut new_logs = Vec::new();
        if let Some(c) = self.client_mut(client_id) {
            c.rx_buf.extend_from_slice(data);
        } else {
            return new_logs;
        }

        loop {
            let parsed = {
                let Some(c) = self.client_mut(client_id) else {
                    break;
                };
                pop_client_command(&mut c.rx_buf)
            };
            match parsed {
                Ok(Some(argv)) => {
                    if argv.is_empty() {
                        continue;
                    }
                    let (replies, entry) = self.exec_command_for_client(client_id, argv, false);
                    let resp3 = self.client(client_id).map(|c| c.resp3).unwrap_or(false);
                    if let Some(c) = self.client_mut(client_id) {
                        for rep in replies {
                            rep.encode_into(&mut c.tx_buf, resp3);
                        }
                    }
                    if let Some(e) = entry {
                        new_logs.push(e);
                    }
                    if self.client(client_id).map(|c| c.closed).unwrap_or(true) {
                        break;
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    let resp3 = self.client(client_id).map(|c| c.resp3).unwrap_or(false);
                    if let Some(c) = self.client_mut(client_id) {
                        RespValue::err(err.clone()).encode_into(&mut c.tx_buf, resp3);
                        c.closed = true;
                    }
                    new_logs.push(self.push_wire_log(client_id, 0, err, true));
                    break;
                }
            }
        }
        new_logs
    }

    /// Execute a single command on behalf of `client_id` (used by GUI, CLI, Lua, AOF replay, and TCP).
    pub fn exec_single(&mut self, client_id: u32, argv: Vec<Vec<u8>>) -> RespValue {
        let (mut replies, _) = self.exec_command_for_client(client_id, argv, false);
        if replies.is_empty() {
            RespValue::ok()
        } else if replies.len() == 1 {
            replies.remove(0)
        } else {
            RespValue::Array(replies)
        }
    }

    /// Replay a saved AOF buffer into this server (no re-logging into AOF).
    pub fn replay_aof_bytes(&mut self, raw: &[u8]) -> (usize, usize) {
        let (cmds, truncated) = parse_aof_commands(raw);
        let prev_aof = self.aof_enabled;
        self.aof_enabled = false;
        let cid = self.clients.first().map(|c| c.id).unwrap_or(1);
        let prev_db = self.client(cid).map(|c| c.db).unwrap_or(0);
        if let Some(c) = self.client_mut(cid) {
            c.db = 0;
        }
        let mut applied = 0usize;
        for argv in cmds {
            let _ = self.exec_command_for_client(cid, argv, true);
            applied += 1;
        }
        if let Some(c) = self.client_mut(cid) {
            c.db = prev_db;
        }
        self.aof_enabled = prev_aof;
        self.aof_buf = raw[..raw.len().saturating_sub(truncated)].to_vec();
        self.dirty_persist = false;
        (applied, truncated)
    }

    pub fn build_snapshot_bytes(&mut self) -> Vec<u8> {
        self.ks.active_expire_cycle();
        let bytes = encode_snapshot(&self.ks);
        if bytes.len() >= 28 {
            self.last_snap_crc =
                u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
        }
        self.last_save_ms = self.ks.now_ms;
        self.dirty_persist = false;
        bytes
    }

    pub fn load_snapshot_bytes(&mut self, bytes: &[u8]) -> Result<(usize, u32), String> {
        let (ks, crc) = decode_snapshot(bytes)?;
        let total = ks.total_keys();
        self.ks = ks;
        self.last_snap_crc = crc;
        self.last_save_ms = self.ks.now_ms;
        self.aof_buf = generate_aof_rewrite(&self.ks);
        self.dirty_persist = false;
        Ok((total, crc))
    }

    pub fn rewrite_aof_now(&mut self) -> Vec<u8> {
        self.ks.active_expire_cycle();
        let rewritten = generate_aof_rewrite(&self.ks);
        self.aof_buf = rewritten.clone();
        self.aof_last_db = None;
        self.aof_rewrites += 1;
        self.dirty_persist = false;
        rewritten
    }

    fn push_wire_log(
        &mut self,
        client_id: u32,
        db: usize,
        cmd_summary: String,
        is_error: bool,
    ) -> MonitorEntry {
        let peer = self
            .client(client_id)
            .map(|c| c.peer.clone())
            .unwrap_or_else(|| String::from("local"));
        let entry = MonitorEntry {
            client_id,
            peer: peer.clone(),
            db,
            cmd_summary: cmd_summary.clone(),
            is_error,
        };
        if self.wire_log.len() >= MAX_WIRE_LOG {
            self.wire_log.pop_front();
        }
        self.wire_log.push_back(entry.clone());

        // Also forward to any TCP client running `MONITOR`!
        let mon_line = format!("{}.000000 [{db} {peer}] {cmd_summary}", self.ks.now_ms / 1000);
        for c in &mut self.clients {
            if c.monitoring && c.id != client_id && !c.closed {
                RespValue::simple(mon_line.clone()).encode_into(&mut c.tx_buf, c.resp3);
            }
        }
        entry
    }

    fn record_aof(&mut self, db: usize, argv: &[Vec<u8>]) {
        if !self.aof_enabled {
            return;
        }
        if self.aof_last_db != Some(db) {
            self.aof_buf.extend_from_slice(&encode_command_vecs(&[
                b"SELECT".to_vec(),
                format!("{db}").into_bytes(),
            ]));
            self.aof_last_db = Some(db);
        }
        self.aof_buf.extend_from_slice(&encode_command_vecs(argv));
        self.dirty_persist = true;
    }

    fn exec_command_for_client(
        &mut self,
        client_id: u32,
        argv: Vec<Vec<u8>>,
        is_replay: bool,
    ) -> (Vec<RespValue>, Option<MonitorEntry>) {
        if argv.is_empty() {
            return (vec![RespValue::err("ERR empty command")], None);
        }
        let cmd_upper = String::from_utf8_lossy(&argv[0]).to_ascii_uppercase();
        let (db, authenticated, in_multi, is_sub) = match self.client(client_id) {
            Some(c) => (c.db, c.authenticated, c.in_multi, c.is_subscribed()),
            None => return (vec![RespValue::err("ERR unknown client")], None),
        };

        // Summary for MONITOR log (mask AUTH, CONFIG SET requirepass/masterauth, HELLO AUTH, ACL)
        let is_config_secret = cmd_upper == "CONFIG"
            && argv.get(1).is_some_and(|a| arg_upper(a) == "SET")
            && argv.get(2).is_some_and(|a| {
                let k = arg_upper(a);
                k.contains("PASS") || k.contains("AUTH") || k.contains("SECRET") || k.contains("TOKEN")
            });
        let is_hello_auth = cmd_upper == "HELLO"
            && argv.iter().skip(1).any(|a| arg_upper(a) == "AUTH");
        let is_acl_secret = cmd_upper == "ACL"
            && argv.get(1).is_some_and(|a| arg_upper(a) == "SETUSER");

        let summary = if cmd_upper == "AUTH" {
            String::from("AUTH ****")
        } else if is_config_secret {
            let key_name = argv
                .get(2)
                .map(|a| String::from_utf8_lossy(a).into_owned())
                .unwrap_or_else(|| String::from("requirepass"));
            format!("CONFIG SET {key_name} ****")
        } else if is_hello_auth {
            String::from("HELLO AUTH ****")
        } else if is_acl_secret {
            String::from("ACL SETUSER ****")
        } else {
            let parts: Vec<String> = argv
                .iter()
                .take(6)
                .map(|a| {
                    let s = escape_bytes_preview(a);
                    if s.len() > 28 {
                        format!("{}..", &s[..26])
                    } else {
                        s
                    }
                })
                .collect();
            if argv.len() > 6 {
                format!("{} (+{} args)", parts.join(" "), argv.len() - 6)
            } else {
                parts.join(" ")
            }
        };

        if !is_replay {
            self.total_commands += 1;
            if let Some(c) = self.client_mut(client_id) {
                c.cmds_run += 1;
                c.last_cmd = cmd_upper.clone();
            }
        }

        // Auth gate
        if !authenticated
            && !matches!(
                cmd_upper.as_str(),
                "AUTH" | "HELLO" | "PING" | "QUIT" | "RESET"
            )
        {
            let err = RespValue::err("NOAUTH Authentication required.");
            let log = if !is_replay {
                Some(self.push_wire_log(client_id, db, summary, true))
            } else {
                None
            };
            return (vec![err], log);
        }

        // Subscribed-mode gate (RESP2 restricts commands while subscribed; RESP3 allows normal cmds too)
        let resp3 = self.client(client_id).map(|c| c.resp3).unwrap_or(false);
        if is_sub
            && !resp3
            && !matches!(
                cmd_upper.as_str(),
                "SUBSCRIBE"
                    | "UNSUBSCRIBE"
                    | "PSUBSCRIBE"
                    | "PUNSUBSCRIBE"
                    | "PING"
                    | "QUIT"
                    | "RESET"
            )
        {
            let err = RespValue::err(
                "ERR Can't execute command in subscribed mode: only (P)SUBSCRIBE / (P)UNSUBSCRIBE / PING / QUIT / RESET are allowed",
            );
            let log = if !is_replay {
                Some(self.push_wire_log(client_id, db, summary, true))
            } else {
                None
            };
            return (vec![err], log);
        }

        // Handle transaction control commands & MULTI queueing
        if in_multi {
            match cmd_upper.as_str() {
                "MULTI" => {
                    let rep = RespValue::err("ERR MULTI calls can not be nested");
                    let log = if !is_replay {
                        Some(self.push_wire_log(client_id, db, summary, true))
                    } else {
                        None
                    };
                    return (vec![rep], log);
                }
                "DISCARD" => {
                    if let Some(c) = self.client_mut(client_id) {
                        c.in_multi = false;
                        c.multi_queue.clear();
                        c.multi_syntax_err = false;
                        c.watched.clear();
                    }
                    let log = if !is_replay {
                        Some(self.push_wire_log(client_id, db, summary, false))
                    } else {
                        None
                    };
                    return (vec![RespValue::ok()], log);
                }
                "WATCH" => {
                    let rep = RespValue::err("ERR WATCH inside MULTI is not allowed");
                    let log = if !is_replay {
                        Some(self.push_wire_log(client_id, db, summary, true))
                    } else {
                        None
                    };
                    return (vec![rep], log);
                }
                "EXEC" => {
                    let rep = self.exec_multi_transaction(client_id, is_replay);
                    let is_err = rep.is_error();
                    let log = if !is_replay {
                        Some(self.push_wire_log(client_id, db, summary, is_err))
                    } else {
                        None
                    };
                    return (vec![rep], log);
                }
                _ => {
                    if let Some(c) = self.client_mut(client_id) {
                        c.multi_queue.push(argv);
                    }
                    let log = if !is_replay {
                        Some(self.push_wire_log(client_id, db, format!("(QUEUED) {summary}"), false))
                    } else {
                        None
                    };
                    return (vec![RespValue::queued()], log);
                }
            }
        }

        let (replies, mutated) = self.dispatch_immediate(client_id, &cmd_upper, &argv);
        if mutated && !is_replay {
            let cur_db = self.client(client_id).map(|c| c.db).unwrap_or(db);
            self.record_aof(cur_db, &argv);
        }
        let is_err = replies.iter().any(RespValue::is_error);
        let log = if !is_replay {
            Some(self.push_wire_log(client_id, db, summary, is_err))
        } else {
            None
        };
        (replies, log)
    }

    fn exec_multi_transaction(&mut self, client_id: u32, is_replay: bool) -> RespValue {
        let (queue, watched, syntax_err) = match self.client_mut(client_id) {
            Some(c) => {
                c.in_multi = false;
                let q = core::mem::take(&mut c.multi_queue);
                let w = core::mem::take(&mut c.watched);
                let se = c.multi_syntax_err;
                c.multi_syntax_err = false;
                (q, w, se)
            }
            None => return RespValue::err("ERR unknown client"),
        };

        if syntax_err {
            return RespValue::err("EXECABORT Transaction discarded because of previous errors.");
        }

        // Verify WATCH optimistic locks!
        for (wdb, wkey, expected_ver) in watched {
            let cur_ver = self.ks.key_version(wdb, &wkey);
            if cur_ver != expected_ver {
                return RespValue::NullArray;
            }
        }

        let mut results = Vec::with_capacity(queue.len());
        for argv in queue {
            if argv.is_empty() {
                results.push(RespValue::err("ERR empty command"));
                continue;
            }
            let cmd = String::from_utf8_lossy(&argv[0]).to_ascii_uppercase();
            let db = self.client(client_id).map(|c| c.db).unwrap_or(0);
            let (mut reps, mutated) = self.dispatch_immediate(client_id, &cmd, &argv);
            if mutated && !is_replay {
                self.record_aof(db, &argv);
            }
            if reps.len() == 1 {
                results.push(reps.remove(0));
            } else {
                results.push(RespValue::Array(reps));
            }
        }
        RespValue::Array(results)
    }

    /// Execute one non-queued command immediately. Returns `(replies, should_log_aof)`.
    fn dispatch_immediate(
        &mut self,
        client_id: u32,
        cmd: &str,
        argv: &[Vec<u8>],
    ) -> (Vec<RespValue>, bool) {
        let db = self.client(client_id).map(|c| c.db).unwrap_or(0);

        match cmd {
            // ── Connection & Protocol ────────────────────────────────────────
            "PING" => {
                if self.client(client_id).map(|c| c.is_subscribed() && !c.resp3).unwrap_or(false) {
                    let msg = argv.get(1).cloned().unwrap_or_default();
                    return (
                        vec![RespValue::Array(vec![
                            RespValue::bulk_str("pong"),
                            RespValue::BulkString(msg),
                        ])],
                        false,
                    );
                }
                if let Some(arg) = argv.get(1) {
                    (vec![RespValue::BulkString(arg.clone())], false)
                } else {
                    (vec![RespValue::simple("PONG")], false)
                }
            }
            "ECHO" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                (vec![RespValue::BulkString(argv[1].clone())], false)
            }
            "QUIT" => {
                if let Some(c) = self.client_mut(client_id) {
                    c.closed = true;
                }
                (vec![RespValue::ok()], false)
            }
            "RESET" => {
                let no_pass = self.password.is_none();
                if let Some(c) = self.client_mut(client_id) {
                    c.db = 0;
                    c.resp3 = false;
                    c.in_multi = false;
                    c.multi_queue.clear();
                    c.watched.clear();
                    c.sub_channels.clear();
                    c.sub_patterns.clear();
                    c.monitoring = false;
                    c.authenticated = no_pass;
                }
                (vec![RespValue::simple("RESET")], false)
            }
            "HELLO" => {
                let mut proto = if self.client(client_id).map(|c| c.resp3).unwrap_or(false) {
                    3i64
                } else {
                    2i64
                };
                if let Some(p_raw) = argv.get(1) {
                    match parse_i64(p_raw) {
                        Ok(2) => proto = 2,
                        Ok(3) => proto = 3,
                        _ => return (vec![RespValue::err("NOPROTO unsupported protocol version")], false),
                    }
                }
                // Optional AUTH / SETNAME modifiers inside HELLO
                let mut i = 2usize;
                while i < argv.len() {
                    let opt = arg_upper(&argv[i]);
                    if opt == "AUTH" && i + 2 < argv.len() {
                        let pass = String::from_utf8_lossy(&argv[i + 2]);
                        if let Some(ref req) = self.password {
                            if req != pass.as_ref() {
                                return (vec![RespValue::err("WRONGPASS invalid username-password pair")], false);
                            }
                        }
                        if let Some(c) = self.client_mut(client_id) {
                            c.authenticated = true;
                        }
                        i += 3;
                    } else if opt == "SETNAME" && i + 1 < argv.len() {
                        let nm = String::from_utf8_lossy(&argv[i + 1]).into_owned();
                        if let Some(c) = self.client_mut(client_id) {
                            c.name = nm;
                        }
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                if let Some(c) = self.client_mut(client_id) {
                    c.resp3 = proto == 3;
                }
                let map = RespValue::Map(vec![
                    (RespValue::bulk_str("server"), RespValue::bulk_str("redis")),
                    (RespValue::bulk_str("version"), RespValue::bulk_str(SERVER_VERSION)),
                    (RespValue::bulk_str("proto"), RespValue::Integer(proto)),
                    (RespValue::bulk_str("id"), RespValue::Integer(client_id as i64)),
                    (RespValue::bulk_str("mode"), RespValue::bulk_str("standalone")),
                    (RespValue::bulk_str("role"), RespValue::bulk_str("master")),
                    (RespValue::bulk_str("modules"), RespValue::Array(Vec::new())),
                ]);
                (vec![map], false)
            }
            "AUTH" => {
                let pass = if argv.len() == 2 {
                    String::from_utf8_lossy(&argv[1]).into_owned()
                } else if argv.len() == 3 {
                    String::from_utf8_lossy(&argv[2]).into_owned()
                } else {
                    return (vec![wrong_arity(cmd)], false);
                };
                match &self.password {
                    None => {
                        if let Some(c) = self.client_mut(client_id) {
                            c.authenticated = true;
                        }
                        (vec![RespValue::ok()], false)
                    }
                    Some(expected) if expected == &pass => {
                        if let Some(c) = self.client_mut(client_id) {
                            c.authenticated = true;
                        }
                        (vec![RespValue::ok()], false)
                    }
                    Some(_) => (vec![RespValue::err("WRONGPASS invalid username-password pair")], false),
                }
            }
            "SELECT" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match parse_i64(&argv[1]) {
                    Ok(idx) if (0..NUM_DBS as i64).contains(&idx) => {
                        if let Some(c) = self.client_mut(client_id) {
                            c.db = idx as usize;
                        }
                        (vec![RespValue::ok()], false)
                    }
                    _ => (vec![RespValue::err("ERR DB index is out of range")], false),
                }
            }
            "CLIENT" => (vec![self.cmd_client(client_id, argv)], false),
            "MONITOR" => {
                if let Some(c) = self.client_mut(client_id) {
                    c.monitoring = true;
                }
                (vec![RespValue::ok()], false)
            }
            "TIME" => {
                let secs = (self.ks.now_ms / 1000) as i64;
                let usecs = ((self.ks.now_ms % 1000) * 1000) as i64;
                (
                    vec![RespValue::Array(vec![
                        RespValue::bulk_str(&format!("{secs}")),
                        RespValue::bulk_str(&format!("{usecs}")),
                    ])],
                    false,
                )
            }
            "DBSIZE" => (vec![RespValue::Integer(self.ks.db_size(db) as i64)], false),
            "FLUSHDB" => {
                self.ks.flush_db(db);
                (vec![RespValue::ok()], true)
            }
            "FLUSHALL" => {
                self.ks.flush_all();
                (vec![RespValue::ok()], true)
            }
            "INFO" => (vec![RespValue::bulk_str(&self.build_info_string())], false),
            "CONFIG" => (vec![self.cmd_config(argv)], false),
            "COMMAND" => {
                let sub = argv.get(1).map(|a| arg_upper(a)).unwrap_or_default();
                if sub == "COUNT" {
                    (vec![RespValue::Integer(108)], false)
                } else {
                    (vec![RespValue::Array(Vec::new())], false)
                }
            }
            "SAVE" | "BGSAVE" => {
                self.pending_save_request = true;
                let _ = self.build_snapshot_bytes();
                (
                    vec![RespValue::simple(if cmd == "BGSAVE" {
                        "Background saving started"
                    } else {
                        "OK"
                    })],
                    false,
                )
            }
            "BGREWRITEAOF" => {
                self.pending_aof_rewrite_request = true;
                let _ = self.rewrite_aof_now();
                (vec![RespValue::simple("Background append only file rewriting started")], false)
            }
            "LASTSAVE" => (vec![RespValue::Integer((self.last_save_ms / 1000) as i64)], false),

            // ── Transactions ─────────────────────────────────────────────────
            "MULTI" => {
                if let Some(c) = self.client_mut(client_id) {
                    c.in_multi = true;
                    c.multi_queue.clear();
                    c.multi_syntax_err = false;
                }
                (vec![RespValue::ok()], false)
            }
            "EXEC" => (vec![RespValue::err("ERR EXEC without MULTI")], false),
            "DISCARD" => (vec![RespValue::err("ERR DISCARD without MULTI")], false),
            "WATCH" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut pairs = Vec::new();
                for k in &argv[1..] {
                    let ver = self.ks.key_version(db, k);
                    pairs.push((db, k.clone(), ver));
                }
                if let Some(c) = self.client_mut(client_id) {
                    c.watched.extend(pairs);
                }
                (vec![RespValue::ok()], false)
            }
            "UNWATCH" => {
                if let Some(c) = self.client_mut(client_id) {
                    c.watched.clear();
                }
                (vec![RespValue::ok()], false)
            }

            // ── Keyspace & TTL ───────────────────────────────────────────────
            "DEL" | "UNLINK" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut n = 0i64;
                for k in &argv[1..] {
                    if self.ks.remove(db, k) {
                        n += 1;
                    }
                }
                (vec![RespValue::Integer(n)], n > 0)
            }
            "EXISTS" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut n = 0i64;
                for k in &argv[1..] {
                    if self.ks.exists(db, k) {
                        n += 1;
                    }
                }
                (vec![RespValue::Integer(n)], false)
            }
            "TYPE" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let t = match self.ks.get(db, &argv[1]) {
                    Some(e) => e.value.kind().redis_type(),
                    None => "none",
                };
                (vec![RespValue::simple(t)], false)
            }
            "KEYS" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                self.ks.active_expire_cycle();
                let pat = &argv[1];
                let mut out = Vec::new();
                if let Some(slot) = self.ks.dbs.get(db) {
                    for k in slot.entries.keys() {
                        if match_glob(pat, k) {
                            out.push(RespValue::BulkString(k.clone()));
                        }
                    }
                }
                (vec![RespValue::Array(out)], false)
            }
            "SCAN" => (vec![self.cmd_scan(db, argv)], false),
            "EXPIRE" | "PEXPIRE" | "EXPIREAT" | "PEXPIREAT" => self.cmd_expire(db, cmd, argv),
            "TTL" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let ms = self.ks.pttl(db, &argv[1]);
                let secs = if ms < 0 { ms } else { (ms + 500) / 1000 };
                (vec![RespValue::Integer(secs)], false)
            }
            "PTTL" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                (vec![RespValue::Integer(self.ks.pttl(db, &argv[1]))], false)
            }
            "PERSIST" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    if e.expires_at_ms.is_some() {
                        e.expires_at_ms = None;
                        return (vec![RespValue::Integer(1)], true);
                    }
                }
                (vec![RespValue::Integer(0)], false)
            }
            "RENAME" | "RENAMENX" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                self.ks.purge_if_expired(db, &argv[1]);
                self.ks.purge_if_expired(db, &argv[2]);
                let Some(entry) = self.ks.dbs[db].entries.get(&argv[1]).cloned() else {
                    return (vec![RespValue::err("ERR no such key")], false);
                };
                if cmd == "RENAMENX" && self.ks.dbs[db].entries.contains_key(&argv[2]) {
                    return (vec![RespValue::Integer(0)], false);
                }
                self.ks.dbs[db].entries.remove(&argv[1]);
                self.ks
                    .insert_entry(db, argv[2].clone(), entry.value, entry.expires_at_ms);
                if cmd == "RENAMENX" {
                    (vec![RespValue::Integer(1)], true)
                } else {
                    (vec![RespValue::ok()], true)
                }
            }
            "COPY" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut replace = false;
                let mut dst_db = db;
                let mut i = 3usize;
                while i < argv.len() {
                    let opt = arg_upper(&argv[i]);
                    if opt == "REPLACE" {
                        replace = true;
                        i += 1;
                    } else if opt == "DB" && i + 1 < argv.len() {
                        if let Ok(d) = parse_i64(&argv[i + 1]) {
                            if (0..NUM_DBS as i64).contains(&d) {
                                dst_db = d as usize;
                            }
                        }
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                self.ks.purge_if_expired(db, &argv[1]);
                self.ks.purge_if_expired(dst_db, &argv[2]);
                let Some(entry) = self.ks.dbs[db].entries.get(&argv[1]).cloned() else {
                    return (vec![RespValue::Integer(0)], false);
                };
                if !replace && self.ks.dbs[dst_db].entries.contains_key(&argv[2]) {
                    return (vec![RespValue::Integer(0)], false);
                }
                self.ks
                    .insert_entry(dst_db, argv[2].clone(), entry.value, entry.expires_at_ms);
                (vec![RespValue::Integer(1)], true)
            }
            "RANDOMKEY" => {
                self.ks.active_expire_cycle();
                let key = self.ks.dbs[db].entries.keys().next().cloned();
                match key {
                    Some(k) => (vec![RespValue::BulkString(k)], false),
                    None => (vec![RespValue::Null], false),
                }
            }

            // ── Strings ──────────────────────────────────────────────────────
            "GET" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Null], false),
                    Some(e) => match &e.value {
                        Value::String(b) => (vec![RespValue::BulkString(b.clone())], false),
                        Value::HyperLogLog(h) => (vec![RespValue::BulkString(h.regs.clone())], false),
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "SET" => self.cmd_set(db, argv),
            "SETEX" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match parse_i64(&argv[2]) {
                    Ok(secs) if secs > 0 => {
                        let exp = self.ks.now_ms.saturating_add((secs as u64) * 1000);
                        self.ks
                            .insert_entry(db, argv[1].clone(), Value::String(argv[3].clone()), Some(exp));
                        (vec![RespValue::ok()], true)
                    }
                    _ => (vec![RespValue::err("ERR invalid expire time in 'setex' command")], false),
                }
            }
            "PSETEX" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match parse_i64(&argv[2]) {
                    Ok(ms) if ms > 0 => {
                        let exp = self.ks.now_ms.saturating_add(ms as u64);
                        self.ks
                            .insert_entry(db, argv[1].clone(), Value::String(argv[3].clone()), Some(exp));
                        (vec![RespValue::ok()], true)
                    }
                    _ => (vec![RespValue::err("ERR invalid expire time in 'psetex' command")], false),
                }
            }
            "SETNX" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                if self.ks.exists(db, &argv[1]) {
                    (vec![RespValue::Integer(0)], false)
                } else {
                    self.ks
                        .insert_entry(db, argv[1].clone(), Value::String(argv[2].clone()), None);
                    (vec![RespValue::Integer(1)], true)
                }
            }
            "GETSET" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let prev = match self.ks.get(db, &argv[1]) {
                    None => RespValue::Null,
                    Some(e) => match &e.value {
                        Value::String(b) => RespValue::BulkString(b.clone()),
                        _ => return (vec![wrong_type()], false),
                    },
                };
                self.ks
                    .insert_entry(db, argv[1].clone(), Value::String(argv[2].clone()), None);
                (vec![prev], true)
            }
            "GETDEL" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let prev = match self.ks.get(db, &argv[1]) {
                    None => return (vec![RespValue::Null], false),
                    Some(e) => match &e.value {
                        Value::String(b) => RespValue::BulkString(b.clone()),
                        _ => return (vec![wrong_type()], false),
                    },
                };
                self.ks.remove(db, &argv[1]);
                (vec![prev], true)
            }
            "MGET" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut out = Vec::with_capacity(argv.len() - 1);
                for k in &argv[1..] {
                    let val = match self.ks.get(db, k) {
                        Some(e) => match &e.value {
                            Value::String(b) => RespValue::BulkString(b.clone()),
                            _ => RespValue::Null,
                        },
                        None => RespValue::Null,
                    };
                    out.push(val);
                }
                (vec![RespValue::Array(out)], false)
            }
            "MSET" | "MSETNX" => {
                if argv.len() < 3 || (argv.len() - 1) % 2 != 0 {
                    return (vec![wrong_arity(cmd)], false);
                }
                if cmd == "MSETNX" {
                    for pair in argv[1..].chunks_exact(2) {
                        if self.ks.exists(db, &pair[0]) {
                            return (vec![RespValue::Integer(0)], false);
                        }
                    }
                }
                for pair in argv[1..].chunks_exact(2) {
                    self.ks
                        .insert_entry(db, pair[0].clone(), Value::String(pair[1].clone()), None);
                }
                if cmd == "MSETNX" {
                    (vec![RespValue::Integer(1)], true)
                } else {
                    (vec![RespValue::ok()], true)
                }
            }
            "INCR" | "DECR" | "INCRBY" | "DECRBY" => self.cmd_incr(db, cmd, argv),
            "INCRBYFLOAT" => self.cmd_incr_by_float(db, argv),
            "APPEND" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                self.ks.purge_if_expired(db, &argv[1]);
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::String(b) => {
                            b.extend_from_slice(&argv[2]);
                            (vec![RespValue::Integer(b.len() as i64)], true)
                        }
                        _ => (vec![wrong_type()], false),
                    }
                } else {
                    let len = argv[2].len() as i64;
                    self.ks
                        .insert_entry(db, argv[1].clone(), Value::String(argv[2].clone()), None);
                    (vec![RespValue::Integer(len)], true)
                }
            }
            "STRLEN" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Integer(0)], false),
                    Some(e) => match &e.value {
                        Value::String(b) => (vec![RespValue::Integer(b.len() as i64)], false),
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "GETRANGE" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let (Ok(start), Ok(end)) = (parse_i64(&argv[2]), parse_i64(&argv[3])) else {
                    return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
                };
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::BulkString(Vec::new())], false),
                    Some(e) => match &e.value {
                        Value::String(b) => {
                            let len = b.len() as i64;
                            if len == 0 {
                                return (vec![RespValue::BulkString(Vec::new())], false);
                            }
                            let mut s = if start < 0 { len + start } else { start };
                            let mut e_i = if end < 0 { len + end } else { end };
                            if s < 0 {
                                s = 0;
                            }
                            if e_i >= len {
                                e_i = len - 1;
                            }
                            if s > e_i || s >= len || e_i < 0 {
                                (vec![RespValue::BulkString(Vec::new())], false)
                            } else {
                                (vec![RespValue::BulkString(b[s as usize..=e_i as usize].to_vec())], false)
                            }
                        }
                        _ => (vec![wrong_type()], false),
                    },
                }
            }

            // ── Bitmaps ──────────────────────────────────────────────────────
            "SETBIT" | "GETBIT" | "BITCOUNT" | "BITPOS" | "BITOP" => {
                self.cmd_bitmap(db, cmd, argv)
            }

            // ── Hashes ───────────────────────────────────────────────────────
            "HSET" | "HMSET" | "HSETNX" | "HGET" | "HMGET" | "HGETALL" | "HDEL" | "HEXISTS"
            | "HINCRBY" | "HINCRBYFLOAT" | "HLEN" | "HKEYS" | "HVALS" | "HSCAN" => {
                self.cmd_hash(db, cmd, argv)
            }

            // ── Lists ────────────────────────────────────────────────────────
            "LPUSH" | "RPUSH" | "LPOP" | "RPOP" | "LRANGE" | "LLEN" | "LINDEX" | "LSET"
            | "LTRIM" | "LREM" | "LMOVE" => self.cmd_list(db, cmd, argv),

            // ── Sets ─────────────────────────────────────────────────────────
            "SADD" | "SREM" | "SMEMBERS" | "SISMEMBER" | "SMISMEMBER" | "SCARD" | "SPOP"
            | "SUNION" | "SINTER" | "SDIFF" | "SUNIONSTORE" | "SINTERSTORE" | "SDIFFSTORE"
            | "SSCAN" => self.cmd_set_type(db, cmd, argv),

            // ── Sorted Sets (ZSet) ───────────────────────────────────────────
            "ZADD" | "ZREM" | "ZSCORE" | "ZMSCORE" | "ZRANK" | "ZREVRANK" | "ZRANGE"
            | "ZREVRANGE" | "ZRANGEBYSCORE" | "ZREVRANGEBYSCORE" | "ZCOUNT" | "ZCARD"
            | "ZINCRBY" | "ZPOPMIN" | "ZPOPMAX" | "ZSCAN" => self.cmd_zset(db, cmd, argv),

            // ── Streams & Consumer Groups ────────────────────────────────────
            "XADD" | "XLEN" | "XRANGE" | "XREVRANGE" | "XDEL" | "XTRIM" | "XREAD" | "XGROUP"
            | "XREADGROUP" | "XACK" | "XPENDING" | "XINFO" => self.cmd_stream(db, cmd, argv),

            // ── HyperLogLog ──────────────────────────────────────────────────
            "PFADD" | "PFCOUNT" | "PFMERGE" | "PFRESTORE" => self.cmd_hll(db, cmd, argv),

            // ── Pub/Sub ──────────────────────────────────────────────────────
            "PUBLISH" | "SUBSCRIBE" | "UNSUBSCRIBE" | "PSUBSCRIBE" | "PUNSUBSCRIBE" | "PUBSUB" => {
                self.cmd_pubsub(client_id, cmd, argv)
            }

            // ── Lua Scripting ────────────────────────────────────────────────
            "EVAL" | "EVALSHA" | "SCRIPT" => self.cmd_script(client_id, cmd, argv),

            _ => (
                vec![RespValue::err(format!("ERR unknown command '{cmd}'"))],
                false,
            ),
        }
    }

    // ── Sub-dispatchers ──────────────────────────────────────────────────────

    fn cmd_client(&mut self, client_id: u32, argv: &[Vec<u8>]) -> RespValue {
        let sub = argv.get(1).map(|a| arg_upper(a)).unwrap_or_default();
        match sub.as_str() {
            "SETNAME" => {
                let nm = argv
                    .get(2)
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .unwrap_or_default();
                if let Some(c) = self.client_mut(client_id) {
                    c.name = nm;
                }
                RespValue::ok()
            }
            "GETNAME" => match self.client(client_id) {
                Some(c) if !c.name.is_empty() => RespValue::bulk_str(&c.name),
                _ => RespValue::Null,
            },
            "ID" => RespValue::Integer(client_id as i64),
            "SETINFO" => RespValue::ok(), // redis-py 5.x compatibility!
            "LIST" => {
                let mut lines = String::new();
                for c in &self.clients {
                    lines.push_str(&format!(
                        "id={} addr={} name={} db={} sub={} psub={} multi={} cmd={} resp={}\n",
                        c.id,
                        c.peer,
                        c.name,
                        c.db,
                        c.sub_channels.len(),
                        c.sub_patterns.len(),
                        if c.in_multi { c.multi_queue.len() as i64 } else { -1 },
                        c.last_cmd,
                        if c.resp3 { 3 } else { 2 },
                    ));
                }
                RespValue::bulk_str(&lines)
            }
            _ => RespValue::err(format!("ERR Unknown subcommand 'CLIENT {sub}'")),
        }
    }

    fn cmd_config(&mut self, argv: &[Vec<u8>]) -> RespValue {
        let sub = argv.get(1).map(|a| arg_upper(a)).unwrap_or_default();
        match sub.as_str() {
            "GET" => {
                let pat = argv.get(2).map(Vec::as_slice).unwrap_or(b"*");
                let kvs = [
                    ("appendonly", if self.aof_enabled { "yes" } else { "no" }),
                    ("databases", "16"),
                    ("requirepass", if self.password.is_some() { "****" } else { "" }),
                    ("maxkeys", ""),
                ];
                let mut pairs = Vec::new();
                for (k, v) in kvs {
                    if match_glob(pat, k.as_bytes()) {
                        let val_str = if k == "maxkeys" {
                            format!("{}", self.ks.max_keys)
                        } else {
                            String::from(v)
                        };
                        pairs.push((RespValue::bulk_str(k), RespValue::bulk_str(&val_str)));
                    }
                }
                RespValue::Map(pairs)
            }
            "SET" if argv.len() >= 4 => {
                let k = arg_upper(&argv[2]);
                let v = String::from_utf8_lossy(&argv[3]).into_owned();
                match k.as_str() {
                    "APPENDONLY" => {
                        self.aof_enabled = v.eq_ignore_ascii_case("yes") || v == "1";
                        RespValue::ok()
                    }
                    "REQUIREPASS" => {
                        self.password = if v.is_empty() { None } else { Some(v) };
                        RespValue::ok()
                    }
                    "MAXKEYS" => {
                        if let Ok(n) = v.parse::<usize>() {
                            self.ks.max_keys = n;
                            RespValue::ok()
                        } else {
                            RespValue::err("ERR Invalid maxkeys value")
                        }
                    }
                    _ => RespValue::ok(),
                }
            }
            _ => RespValue::err("ERR unsupported CONFIG subcommand"),
        }
    }

    fn cmd_scan(&mut self, db: usize, argv: &[Vec<u8>]) -> RespValue {
        if argv.len() < 2 {
            return wrong_arity("SCAN");
        }
        let cursor = parse_i64(&argv[1]).unwrap_or(0).max(0) as usize;
        let mut pat: &[u8] = b"*";
        let mut count: usize = 20;
        let mut type_filter: Option<String> = None;
        let mut i = 2usize;
        while i < argv.len() {
            let opt = arg_upper(&argv[i]);
            if opt == "MATCH" && i + 1 < argv.len() {
                pat = &argv[i + 1];
                i += 2;
            } else if opt == "COUNT" && i + 1 < argv.len() {
                count = parse_i64(&argv[i + 1]).unwrap_or(20).max(1) as usize;
                i += 2;
            } else if opt == "TYPE" && i + 1 < argv.len() {
                type_filter = Some(String::from_utf8_lossy(&argv[i + 1]).to_ascii_lowercase());
                i += 2;
            } else {
                i += 1;
            }
        }
        self.ks.active_expire_cycle();
        let all: Vec<Vec<u8>> = self.ks.dbs[db]
            .entries
            .iter()
            .filter(|(k, e)| {
                match_glob(pat, k)
                    && type_filter
                        .as_deref()
                        .map_or(true, |tf| e.value.kind().redis_type() == tf)
            })
            .map(|(k, _)| k.clone())
            .collect();
        let end = cursor.saturating_add(count).min(all.len());
        let next_cursor = if end >= all.len() { 0 } else { end };
        let batch = if cursor < all.len() {
            all[cursor..end]
                .iter()
                .map(|k| RespValue::BulkString(k.clone()))
                .collect()
        } else {
            Vec::new()
        };
        RespValue::Array(vec![
            RespValue::bulk_str(&format!("{next_cursor}")),
            RespValue::Array(batch),
        ])
    }

    fn cmd_expire(&mut self, db: usize, cmd: &str, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        if argv.len() < 3 {
            return (vec![wrong_arity(cmd)], false);
        }
        let Ok(raw_t) = parse_i64(&argv[2]) else {
            return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
        };
        self.ks.purge_if_expired(db, &argv[1]);
        if !self.ks.dbs[db].entries.contains_key(&argv[1]) {
            return (vec![RespValue::Integer(0)], false);
        }
        let target_ms: i64 = match cmd {
            "EXPIRE" => (self.ks.now_ms as i64).saturating_add(raw_t.saturating_mul(1000)),
            "PEXPIRE" => (self.ks.now_ms as i64).saturating_add(raw_t),
            "EXPIREAT" => raw_t.saturating_mul(1000),
            "PEXPIREAT" => raw_t,
            _ => unreachable!(),
        };
        if target_ms <= self.ks.now_ms as i64 {
            self.ks.remove(db, &argv[1]);
            return (vec![RespValue::Integer(1)], true);
        }
        if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
            e.expires_at_ms = Some(target_ms as u64);
            (vec![RespValue::Integer(1)], true)
        } else {
            (vec![RespValue::Integer(0)], false)
        }
    }

    fn cmd_set(&mut self, db: usize, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        if argv.len() < 3 {
            return (vec![wrong_arity("SET")], false);
        }
        let key = &argv[1];
        let val = &argv[2];
        let mut nx = false;
        let mut xx = false;
        let mut get_old = false;
        let mut keep_ttl = false;
        let mut new_exp: Option<u64> = None;

        let mut i = 3usize;
        while i < argv.len() {
            let opt = arg_upper(&argv[i]);
            match opt.as_str() {
                "NX" => {
                    nx = true;
                    i += 1;
                }
                "XX" => {
                    xx = true;
                    i += 1;
                }
                "GET" => {
                    get_old = true;
                    i += 1;
                }
                "KEEPTTL" => {
                    keep_ttl = true;
                    i += 1;
                }
                "EX" | "PX" | "EXAT" | "PXAT" => {
                    if i + 1 >= argv.len() {
                        return (vec![RespValue::err("ERR syntax error")], false);
                    }
                    let Ok(n) = parse_i64(&argv[i + 1]) else {
                        return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
                    };
                    if n <= 0 {
                        return (vec![RespValue::err("ERR invalid expire time in 'set' command")], false);
                    }
                    new_exp = Some(match opt.as_str() {
                        "EX" => self.ks.now_ms.saturating_add((n as u64) * 1000),
                        "PX" => self.ks.now_ms.saturating_add(n as u64),
                        "EXAT" => (n as u64).saturating_mul(1000),
                        "PXAT" => n as u64,
                        _ => unreachable!(),
                    });
                    i += 2;
                }
                _ => return (vec![RespValue::err("ERR syntax error")], false),
            }
        }
        if nx && xx {
            return (vec![RespValue::err("ERR XX and NX options at the same time are not compatible")], false);
        }

        self.ks.purge_if_expired(db, key);
        let existing = self.ks.dbs[db].entries.get(key).cloned();
        let prev_resp = match &existing {
            None => RespValue::Null,
            Some(e) => match &e.value {
                Value::String(b) => RespValue::BulkString(b.clone()),
                _ => {
                    if get_old {
                        return (vec![wrong_type()], false);
                    }
                    RespValue::Null
                }
            },
        };

        if nx && existing.is_some() {
            return (vec![if get_old { prev_resp } else { RespValue::Null }], false);
        }
        if xx && existing.is_none() {
            return (vec![if get_old { prev_resp } else { RespValue::Null }], false);
        }
        let exp = if keep_ttl {
            existing.and_then(|e| e.expires_at_ms)
        } else {
            new_exp
        };
        self.ks
            .insert_entry(db, key.clone(), Value::String(val.clone()), exp);
        (vec![if get_old { prev_resp } else { RespValue::ok() }], true)
    }

    fn cmd_incr(&mut self, db: usize, cmd: &str, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        let delta: i64 = match cmd {
            "INCR" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                1
            }
            "DECR" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                -1
            }
            "INCRBY" | "DECRBY" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match parse_i64(&argv[2]) {
                    Ok(v) => if cmd == "DECRBY" { -v } else { v },
                    Err(e) => return (vec![RespValue::err(e)], false),
                }
            }
            _ => unreachable!(),
        };
        self.ks.purge_if_expired(db, &argv[1]);
        let (cur, prev_exp) = match self.ks.dbs[db].entries.get(&argv[1]) {
            None => (0i64, None),
            Some(e) => match &e.value {
                Value::String(b) => match parse_i64(b) {
                    Ok(v) => (v, e.expires_at_ms),
                    Err(_) => {
                        return (
                            vec![RespValue::err("ERR value is not an integer or out of range")],
                            false,
                        )
                    }
                },
                _ => return (vec![wrong_type()], false),
            },
        };
        let Some(next) = cur.checked_add(delta) else {
            return (vec![RespValue::err("ERR increment or decrement would overflow")], false);
        };
        self.ks.insert_entry(
            db,
            argv[1].clone(),
            Value::String(format!("{next}").into_bytes()),
            prev_exp,
        );
        (vec![RespValue::Integer(next)], true)
    }

    fn cmd_incr_by_float(&mut self, db: usize, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        if argv.len() != 3 {
            return (vec![wrong_arity("INCRBYFLOAT")], false);
        }
        let delta_s = String::from_utf8_lossy(&argv[2]);
        let Ok(delta) = parse_score(&delta_s) else {
            return (vec![RespValue::err("ERR value is not a valid float")], false);
        };
        self.ks.purge_if_expired(db, &argv[1]);
        let (cur, prev_exp) = match self.ks.dbs[db].entries.get(&argv[1]) {
            None => (0i64, None),
            Some(e) => match &e.value {
                Value::String(b) => match parse_score(&String::from_utf8_lossy(b)) {
                    Ok(v) => (v, e.expires_at_ms),
                    Err(_) => return (vec![RespValue::err("ERR value is not a valid float")], false),
                },
                _ => return (vec![wrong_type()], false),
            },
        };
        let next = cur.saturating_add(delta);
        let formatted = format_score(next);
        self.ks.insert_entry(
            db,
            argv[1].clone(),
            Value::String(formatted.as_bytes().to_vec()),
            prev_exp,
        );
        (vec![RespValue::bulk_str(&formatted)], true)
    }

    fn cmd_bitmap(&mut self, db: usize, cmd: &str, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        match cmd {
            "SETBIT" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let Ok(off) = parse_i64(&argv[2]) else {
                    return (vec![RespValue::err("ERR bit offset is not an integer or out of range")], false);
                };
                let Ok(bit) = parse_i64(&argv[3]) else {
                    return (vec![RespValue::err("ERR bit is not an integer or out of range")], false);
                };
                if off < 0 || (bit != 0 && bit != 1) {
                    return (vec![RespValue::err("ERR bit or offset out of range")], false);
                }
                self.ks.purge_if_expired(db, &argv[1]);
                let mut buf = match self.ks.dbs[db].entries.get(&argv[1]) {
                    None => Vec::new(),
                    Some(e) => match &e.value {
                        Value::String(b) => b.clone(),
                        _ => return (vec![wrong_type()], false),
                    },
                };
                let prev_exp = self.ks.dbs[db].entries.get(&argv[1]).and_then(|e| e.expires_at_ms);
                match bitmap::set_bit(&mut buf, off as usize, bit as u8) {
                    Ok(prev) => {
                        self.ks
                            .insert_entry(db, argv[1].clone(), Value::String(buf), prev_exp);
                        (vec![RespValue::Integer(prev as i64)], true)
                    }
                    Err(e) => (vec![RespValue::err(e)], false),
                }
            }
            "GETBIT" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let Ok(off) = parse_i64(&argv[2]) else {
                    return (vec![RespValue::err("ERR bit offset is not an integer or out of range")], false);
                };
                if off < 0 {
                    return (vec![RespValue::err("ERR bit offset is not an integer or out of range")], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Integer(0)], false),
                    Some(e) => match &e.value {
                        Value::String(b) => (vec![RespValue::Integer(bitmap::get_bit(b, off as usize) as i64)], false),
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "BITCOUNT" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let range = if argv.len() >= 4 {
                    let (Ok(s), Ok(e)) = (parse_i64(&argv[2]), parse_i64(&argv[3])) else {
                        return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
                    };
                    let unit = if argv.len() >= 5 && arg_upper(&argv[4]) == "BIT" {
                        BitUnit::Bit
                    } else {
                        BitUnit::Byte
                    };
                    Some((s, e, unit))
                } else {
                    None
                };
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Integer(0)], false),
                    Some(e) => match &e.value {
                        Value::String(b) => (vec![RespValue::Integer(bitmap::bit_count(b, range) as i64)], false),
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "BITPOS" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let Ok(bit) = parse_i64(&argv[2]) else {
                    return (vec![RespValue::err("ERR bit is not an integer or out of range")], false);
                };
                if bit != 0 && bit != 1 {
                    return (vec![RespValue::err("ERR The bit argument must be 1 or 0.")], false);
                }
                let start = argv.get(3).and_then(|a| parse_i64(a).ok());
                let end = argv.get(4).and_then(|a| parse_i64(a).ok());
                let unit = if argv.get(5).map(|a| arg_upper(a)).as_deref() == Some("BIT") {
                    BitUnit::Bit
                } else {
                    BitUnit::Byte
                };
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Integer(if bit == 0 { 0 } else { -1 })], false),
                    Some(e) => match &e.value {
                        Value::String(b) => (vec![RespValue::Integer(bitmap::bit_pos(b, bit as u8, start, end, unit))], false),
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "BITOP" => {
                if argv.len() < 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let op = match arg_upper(&argv[1]).as_str() {
                    "AND" => BitOp::And,
                    "OR" => BitOp::Or,
                    "XOR" => BitOp::Xor,
                    "NOT" => BitOp::Not,
                    _ => return (vec![RespValue::err("ERR syntax error")], false),
                };
                let mut bufs: Vec<Vec<u8>> = Vec::new();
                for k in &argv[3..] {
                    match self.ks.get(db, k) {
                        None => bufs.push(Vec::new()),
                        Some(e) => match &e.value {
                            Value::String(b) => bufs.push(b.clone()),
                            _ => return (vec![wrong_type()], false),
                        },
                    }
                }
                let refs: Vec<&[u8]> = bufs.iter().map(Vec::as_slice).collect();
                match bitmap::bit_op(op, &refs) {
                    Ok(res) => {
                        let len = res.len() as i64;
                        if res.is_empty() {
                            self.ks.remove(db, &argv[2]);
                        } else {
                            self.ks.insert_entry(db, argv[2].clone(), Value::String(res), None);
                        }
                        (vec![RespValue::Integer(len)], true)
                    }
                    Err(e) => (vec![RespValue::err(e)], false),
                }
            }
            _ => unreachable!(),
        }
    }

    fn cmd_hash(&mut self, db: usize, cmd: &str, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        match cmd {
            "HSET" | "HMSET" => {
                if argv.len() < 4 || (argv.len() - 2) % 2 != 0 {
                    return (vec![wrong_arity(cmd)], false);
                }
                self.ks.purge_if_expired(db, &argv[1]);
                let mut added = 0i64;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Hash(m) => {
                            for pair in argv[2..].chunks_exact(2) {
                                if m.insert(pair[0].clone(), pair[1].clone()).is_none() {
                                    added += 1;
                                }
                            }
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                } else {
                    let mut m = BTreeMap::new();
                    for pair in argv[2..].chunks_exact(2) {
                        if m.insert(pair[0].clone(), pair[1].clone()).is_none() {
                            added += 1;
                        }
                    }
                    self.ks.insert_entry(db, argv[1].clone(), Value::Hash(m), None);
                }
                if cmd == "HMSET" {
                    (vec![RespValue::ok()], true)
                } else {
                    (vec![RespValue::Integer(added)], true)
                }
            }
            "HSETNX" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                self.ks.purge_if_expired(db, &argv[1]);
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Hash(m) => {
                            if m.contains_key(&argv[2]) {
                                (vec![RespValue::Integer(0)], false)
                            } else {
                                m.insert(argv[2].clone(), argv[3].clone());
                                (vec![RespValue::Integer(1)], true)
                            }
                        }
                        _ => (vec![wrong_type()], false),
                    }
                } else {
                    let mut m = BTreeMap::new();
                    m.insert(argv[2].clone(), argv[3].clone());
                    self.ks.insert_entry(db, argv[1].clone(), Value::Hash(m), None);
                    (vec![RespValue::Integer(1)], true)
                }
            }
            "HGET" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Null], false),
                    Some(e) => match &e.value {
                        Value::Hash(m) => match m.get(&argv[2]) {
                            Some(v) => (vec![RespValue::BulkString(v.clone())], false),
                            None => (vec![RespValue::Null], false),
                        },
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "HMGET" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Array(vec![RespValue::Null; argv.len() - 2])], false),
                    Some(e) => match &e.value {
                        Value::Hash(m) => {
                            let items = argv[2..]
                                .iter()
                                .map(|f| match m.get(f) {
                                    Some(v) => RespValue::BulkString(v.clone()),
                                    None => RespValue::Null,
                                })
                                .collect();
                            (vec![RespValue::Array(items)], false)
                        }
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "HGETALL" => {
                if argv.len() != 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Map(Vec::new())], false),
                    Some(e) => match &e.value {
                        Value::Hash(m) => {
                            let pairs = m
                                .iter()
                                .map(|(k, v)| {
                                    (RespValue::BulkString(k.clone()), RespValue::BulkString(v.clone()))
                                })
                                .collect();
                            (vec![RespValue::Map(pairs)], false)
                        }
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "HDEL" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut removed = 0i64;
                let mut empty = false;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Hash(m) => {
                            for f in &argv[2..] {
                                if m.remove(f).is_some() {
                                    removed += 1;
                                }
                            }
                            empty = m.is_empty();
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                }
                if empty {
                    self.ks.remove(db, &argv[1]);
                }
                (vec![RespValue::Integer(removed)], removed > 0)
            }
            "HEXISTS" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Integer(0)], false),
                    Some(e) => match &e.value {
                        Value::Hash(m) => (vec![RespValue::Integer(i64::from(m.contains_key(&argv[2])))], false),
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "HINCRBY" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let Ok(delta) = parse_i64(&argv[3]) else {
                    return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
                };
                self.ks.purge_if_expired(db, &argv[1]);
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Hash(m) => {
                            let cur = match m.get(&argv[2]) {
                                None => 0,
                                Some(b) => match parse_i64(b) {
                                    Ok(v) => v,
                                    Err(_) => return (vec![RespValue::err("ERR hash value is not an integer")], false),
                                },
                            };
                            let next = cur.saturating_add(delta);
                            m.insert(argv[2].clone(), format!("{next}").into_bytes());
                            (vec![RespValue::Integer(next)], true)
                        }
                        _ => (vec![wrong_type()], false),
                    }
                } else {
                    let mut m = BTreeMap::new();
                    m.insert(argv[2].clone(), format!("{delta}").into_bytes());
                    self.ks.insert_entry(db, argv[1].clone(), Value::Hash(m), None);
                    (vec![RespValue::Integer(delta)], true)
                }
            }
            "HINCRBYFLOAT" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let Ok(delta) = parse_score(&String::from_utf8_lossy(&argv[3])) else {
                    return (vec![RespValue::err("ERR value is not a valid float")], false);
                };
                self.ks.purge_if_expired(db, &argv[1]);
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Hash(m) => {
                            let cur = match m.get(&argv[2]) {
                                None => 0,
                                Some(b) => match parse_score(&String::from_utf8_lossy(b)) {
                                    Ok(v) => v,
                                    Err(_) => return (vec![RespValue::err("ERR hash value is not a float")], false),
                                },
                            };
                            let s = format_score(cur.saturating_add(delta));
                            m.insert(argv[2].clone(), s.as_bytes().to_vec());
                            (vec![RespValue::bulk_str(&s)], true)
                        }
                        _ => (vec![wrong_type()], false),
                    }
                } else {
                    let s = format_score(delta);
                    let mut m = BTreeMap::new();
                    m.insert(argv[2].clone(), s.as_bytes().to_vec());
                    self.ks.insert_entry(db, argv[1].clone(), Value::Hash(m), None);
                    (vec![RespValue::bulk_str(&s)], true)
                }
            }
            "HLEN" => match self.ks.get(db, &argv[1]) {
                None => (vec![RespValue::Integer(0)], false),
                Some(e) => match &e.value {
                    Value::Hash(m) => (vec![RespValue::Integer(m.len() as i64)], false),
                    _ => (vec![wrong_type()], false),
                },
            },
            "HKEYS" => match self.ks.get(db, &argv[1]) {
                None => (vec![RespValue::Array(Vec::new())], false),
                Some(e) => match &e.value {
                    Value::Hash(m) => (
                        vec![RespValue::Array(
                            m.keys().map(|k| RespValue::BulkString(k.clone())).collect(),
                        )],
                        false,
                    ),
                    _ => (vec![wrong_type()], false),
                },
            },
            "HVALS" => match self.ks.get(db, &argv[1]) {
                None => (vec![RespValue::Array(Vec::new())], false),
                Some(e) => match &e.value {
                    Value::Hash(m) => (
                        vec![RespValue::Array(
                            m.values().map(|v| RespValue::BulkString(v.clone())).collect(),
                        )],
                        false,
                    ),
                    _ => (vec![wrong_type()], false),
                },
            },
            "HSCAN" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let pat = parse_match_opt(&argv[3..]);
                let mut items = Vec::new();
                if let Some(e) = self.ks.get(db, &argv[1]) {
                    if let Value::Hash(m) = &e.value {
                        for (k, v) in m {
                            if match_glob(pat, k) {
                                items.push(RespValue::BulkString(k.clone()));
                                items.push(RespValue::BulkString(v.clone()));
                            }
                        }
                    } else {
                        return (vec![wrong_type()], false);
                    }
                }
                (
                    vec![RespValue::Array(vec![
                        RespValue::bulk_str("0"),
                        RespValue::Array(items),
                    ])],
                    false,
                )
            }
            _ => unreachable!(),
        }
    }

    fn cmd_list(&mut self, db: usize, cmd: &str, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        match cmd {
            "LPUSH" | "RPUSH" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                self.ks.purge_if_expired(db, &argv[1]);
                let len = if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::List(l) => {
                            for v in &argv[2..] {
                                if cmd == "LPUSH" {
                                    l.push_front(v.clone());
                                } else {
                                    l.push_back(v.clone());
                                }
                            }
                            l.len()
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                } else {
                    let mut l = VecDeque::new();
                    for v in &argv[2..] {
                        if cmd == "LPUSH" {
                            l.push_front(v.clone());
                        } else {
                            l.push_back(v.clone());
                        }
                    }
                    let n = l.len();
                    self.ks.insert_entry(db, argv[1].clone(), Value::List(l), None);
                    n
                };
                (vec![RespValue::Integer(len as i64)], true)
            }
            "LPOP" | "RPOP" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let count_arg = argv.get(2).and_then(|a| parse_i64(a).ok());
                let mut popped = Vec::new();
                let mut empty = false;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::List(l) => {
                            let n = count_arg.unwrap_or(1).max(0) as usize;
                            for _ in 0..n {
                                let item = if cmd == "LPOP" {
                                    l.pop_front()
                                } else {
                                    l.pop_back()
                                };
                                match item {
                                    Some(v) => popped.push(v),
                                    None => break,
                                }
                            }
                            empty = l.is_empty();
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                }
                if empty {
                    self.ks.remove(db, &argv[1]);
                }
                if popped.is_empty() {
                    (vec![RespValue::Null], false)
                } else if count_arg.is_some() {
                    (
                        vec![RespValue::Array(
                            popped.into_iter().map(RespValue::BulkString).collect(),
                        )],
                        true,
                    )
                } else {
                    (vec![RespValue::BulkString(popped.remove(0))], true)
                }
            }
            "LRANGE" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let (Ok(start), Ok(stop)) = (parse_i64(&argv[2]), parse_i64(&argv[3])) else {
                    return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
                };
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Array(Vec::new())], false),
                    Some(e) => match &e.value {
                        Value::List(l) => {
                            let len = l.len() as i64;
                            let mut s = if start < 0 { len + start } else { start };
                            let mut end = if stop < 0 { len + stop } else { stop };
                            if s < 0 {
                                s = 0;
                            }
                            if end >= len {
                                end = len - 1;
                            }
                            if s > end || s >= len || end < 0 {
                                (vec![RespValue::Array(Vec::new())], false)
                            } else {
                                let items = (s as usize..=end as usize)
                                    .filter_map(|idx| l.get(idx))
                                    .map(|v| RespValue::BulkString(v.clone()))
                                    .collect();
                                (vec![RespValue::Array(items)], false)
                            }
                        }
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "LLEN" => match self.ks.get(db, &argv[1]) {
                None => (vec![RespValue::Integer(0)], false),
                Some(e) => match &e.value {
                    Value::List(l) => (vec![RespValue::Integer(l.len() as i64)], false),
                    _ => (vec![wrong_type()], false),
                },
            },
            "LINDEX" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let Ok(idx) = parse_i64(&argv[2]) else {
                    return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
                };
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Null], false),
                    Some(e) => match &e.value {
                        Value::List(l) => {
                            let i = if idx < 0 { l.len() as i64 + idx } else { idx };
                            if i < 0 || i >= l.len() as i64 {
                                (vec![RespValue::Null], false)
                            } else {
                                (vec![RespValue::BulkString(l[i as usize].clone())], false)
                            }
                        }
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "LSET" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let Ok(idx) = parse_i64(&argv[2]) else {
                    return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
                };
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::List(l) => {
                            let i = if idx < 0 { l.len() as i64 + idx } else { idx };
                            if i < 0 || i >= l.len() as i64 {
                                (vec![RespValue::err("ERR index out of range")], false)
                            } else {
                                l[i as usize] = argv[3].clone();
                                (vec![RespValue::ok()], true)
                            }
                        }
                        _ => (vec![wrong_type()], false),
                    }
                } else {
                    (vec![RespValue::err("ERR no such key")], false)
                }
            }
            "LTRIM" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let (Ok(start), Ok(stop)) = (parse_i64(&argv[2]), parse_i64(&argv[3])) else {
                    return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
                };
                let mut empty = false;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::List(l) => {
                            let len = l.len() as i64;
                            let mut s = if start < 0 { len + start } else { start };
                            let mut end = if stop < 0 { len + stop } else { stop };
                            if s < 0 {
                                s = 0;
                            }
                            if end >= len {
                                end = len - 1;
                            }
                            if s > end || s >= len || end < 0 {
                                l.clear();
                            } else {
                                let kept: VecDeque<Vec<u8>> = l
                                    .iter()
                                    .skip(s as usize)
                                    .take((end - s + 1) as usize)
                                    .cloned()
                                    .collect();
                                *l = kept;
                            }
                            empty = l.is_empty();
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                }
                if empty {
                    self.ks.remove(db, &argv[1]);
                }
                (vec![RespValue::ok()], true)
            }
            "LREM" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let Ok(count) = parse_i64(&argv[2]) else {
                    return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
                };
                let mut removed = 0i64;
                let mut empty = false;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::List(l) => {
                            let target = &argv[3];
                            if count == 0 {
                                let before = l.len();
                                l.retain(|v| v != target);
                                removed = (before - l.len()) as i64;
                            } else if count > 0 {
                                let mut rem = count;
                                let mut next = VecDeque::with_capacity(l.len());
                                for v in l.drain(..) {
                                    if rem > 0 && &v == target {
                                        rem -= 1;
                                        removed += 1;
                                    } else {
                                        next.push_back(v);
                                    }
                                }
                                *l = next;
                            } else {
                                let mut rem = -count;
                                let mut next = VecDeque::with_capacity(l.len());
                                for v in l.drain(..).rev() {
                                    if rem > 0 && &v == target {
                                        rem -= 1;
                                        removed += 1;
                                    } else {
                                        next.push_front(v);
                                    }
                                }
                                *l = next;
                            }
                            empty = l.is_empty();
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                }
                if empty {
                    self.ks.remove(db, &argv[1]);
                }
                (vec![RespValue::Integer(removed)], removed > 0)
            }
            "LMOVE" => {
                if argv.len() != 5 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let from_left = arg_upper(&argv[3]) == "LEFT";
                let to_left = arg_upper(&argv[4]) == "LEFT";
                let mut item: Option<Vec<u8>> = None;
                let mut empty = false;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::List(l) => {
                            item = if from_left { l.pop_front() } else { l.pop_back() };
                            empty = l.is_empty();
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                }
                if empty {
                    self.ks.remove(db, &argv[1]);
                }
                let Some(val) = item else {
                    return (vec![RespValue::Null], false);
                };
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[2]) {
                    match &mut e.value {
                        Value::List(l) => {
                            if to_left {
                                l.push_front(val.clone());
                            } else {
                                l.push_back(val.clone());
                            }
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                } else {
                    let mut l = VecDeque::new();
                    l.push_back(val.clone());
                    self.ks.insert_entry(db, argv[2].clone(), Value::List(l), None);
                }
                (vec![RespValue::BulkString(val)], true)
            }
            _ => unreachable!(),
        }
    }

    fn cmd_set_type(&mut self, db: usize, cmd: &str, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        match cmd {
            "SADD" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                self.ks.purge_if_expired(db, &argv[1]);
                let mut added = 0i64;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Set(s) => {
                            for m in &argv[2..] {
                                if s.insert(m.clone()) {
                                    added += 1;
                                }
                            }
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                } else {
                    let mut s = BTreeSet::new();
                    for m in &argv[2..] {
                        if s.insert(m.clone()) {
                            added += 1;
                        }
                    }
                    self.ks.insert_entry(db, argv[1].clone(), Value::Set(s), None);
                }
                (vec![RespValue::Integer(added)], added > 0)
            }
            "SREM" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut removed = 0i64;
                let mut empty = false;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Set(s) => {
                            for m in &argv[2..] {
                                if s.remove(m) {
                                    removed += 1;
                                }
                            }
                            empty = s.is_empty();
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                }
                if empty {
                    self.ks.remove(db, &argv[1]);
                }
                (vec![RespValue::Integer(removed)], removed > 0)
            }
            "SMEMBERS" => match self.ks.get(db, &argv[1]) {
                None => (vec![RespValue::Set(Vec::new())], false),
                Some(e) => match &e.value {
                    Value::Set(s) => (
                        vec![RespValue::Set(
                            s.iter().map(|m| RespValue::BulkString(m.clone())).collect(),
                        )],
                        false,
                    ),
                    _ => (vec![wrong_type()], false),
                },
            },
            "SISMEMBER" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Integer(0)], false),
                    Some(e) => match &e.value {
                        Value::Set(s) => (vec![RespValue::Integer(i64::from(s.contains(&argv[2])))], false),
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "SMISMEMBER" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Array(vec![RespValue::Integer(0); argv.len() - 2])], false),
                    Some(e) => match &e.value {
                        Value::Set(s) => (
                            vec![RespValue::Array(
                                argv[2..]
                                    .iter()
                                    .map(|m| RespValue::Integer(i64::from(s.contains(m))))
                                    .collect(),
                            )],
                            false,
                        ),
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "SCARD" => match self.ks.get(db, &argv[1]) {
                None => (vec![RespValue::Integer(0)], false),
                Some(e) => match &e.value {
                    Value::Set(s) => (vec![RespValue::Integer(s.len() as i64)], false),
                    _ => (vec![wrong_type()], false),
                },
            },
            "SPOP" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let cnt = argv.get(2).and_then(|a| parse_i64(a).ok());
                let mut popped = Vec::new();
                let mut empty = false;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Set(s) => {
                            let n = cnt.unwrap_or(1).max(0) as usize;
                            for _ in 0..n {
                                if let Some(first) = s.iter().next().cloned() {
                                    s.remove(&first);
                                    popped.push(first);
                                } else {
                                    break;
                                }
                            }
                            empty = s.is_empty();
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                }
                if empty {
                    self.ks.remove(db, &argv[1]);
                }
                if popped.is_empty() {
                    (vec![RespValue::Null], false)
                } else if cnt.is_some() {
                    (
                        vec![RespValue::Array(
                            popped.into_iter().map(RespValue::BulkString).collect(),
                        )],
                        true,
                    )
                } else {
                    (vec![RespValue::BulkString(popped.remove(0))], true)
                }
            }
            "SUNION" | "SINTER" | "SDIFF" | "SUNIONSTORE" | "SINTERSTORE" | "SDIFFSTORE" => {
                let is_store = cmd.ends_with("STORE");
                let key_start = if is_store { 2 } else { 1 };
                if argv.len() <= key_start {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut sets: Vec<BTreeSet<Vec<u8>>> = Vec::new();
                for k in &argv[key_start..] {
                    match self.ks.get(db, k) {
                        None => sets.push(BTreeSet::new()),
                        Some(e) => match &e.value {
                            Value::Set(s) => sets.push(s.clone()),
                            _ => return (vec![wrong_type()], false),
                        },
                    }
                }
                let mut res = sets.first().cloned().unwrap_or_default();
                for other in sets.iter().skip(1) {
                    if cmd.starts_with("SUNION") {
                        for m in other {
                            res.insert(m.clone());
                        }
                    } else if cmd.starts_with("SINTER") {
                        res.retain(|m| other.contains(m));
                    } else {
                        res.retain(|m| !other.contains(m));
                    }
                }
                if is_store {
                    let n = res.len() as i64;
                    if res.is_empty() {
                        self.ks.remove(db, &argv[1]);
                    } else {
                        self.ks.insert_entry(db, argv[1].clone(), Value::Set(res), None);
                    }
                    (vec![RespValue::Integer(n)], true)
                } else {
                    (
                        vec![RespValue::Set(
                            res.into_iter().map(RespValue::BulkString).collect(),
                        )],
                        false,
                    )
                }
            }
            "SSCAN" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let pat = parse_match_opt(&argv[3..]);
                let mut items = Vec::new();
                if let Some(e) = self.ks.get(db, &argv[1]) {
                    if let Value::Set(s) = &e.value {
                        for m in s {
                            if match_glob(pat, m) {
                                items.push(RespValue::BulkString(m.clone()));
                            }
                        }
                    } else {
                        return (vec![wrong_type()], false);
                    }
                }
                (
                    vec![RespValue::Array(vec![
                        RespValue::bulk_str("0"),
                        RespValue::Array(items),
                    ])],
                    false,
                )
            }
            _ => unreachable!(),
        }
    }

    fn cmd_zset(&mut self, db: usize, cmd: &str, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        match cmd {
            "ZADD" => {
                if argv.len() < 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut opts = ZAddOpts::default();
                let mut incr = false;
                let mut i = 2usize;
                while i < argv.len() {
                    match arg_upper(&argv[i]).as_str() {
                        "NX" => {
                            opts.nx = true;
                            i += 1;
                        }
                        "XX" => {
                            opts.xx = true;
                            i += 1;
                        }
                        "GT" => {
                            opts.gt = true;
                            i += 1;
                        }
                        "LT" => {
                            opts.lt = true;
                            i += 1;
                        }
                        "CH" => {
                            opts.ch = true;
                            i += 1;
                        }
                        "INCR" => {
                            incr = true;
                            i += 1;
                        }
                        _ => break,
                    }
                }
                let rem = &argv[i..];
                if rem.is_empty() || rem.len() % 2 != 0 {
                    return (vec![RespValue::err("ERR syntax error")], false);
                }
                let mut pairs = Vec::with_capacity(rem.len() / 2);
                for chunk in rem.chunks_exact(2) {
                    match parse_score(&String::from_utf8_lossy(&chunk[0])) {
                        Ok(sc) => pairs.push((sc, chunk[1].clone())),
                        Err(e) => return (vec![RespValue::err(e)], false),
                    }
                }
                self.ks.purge_if_expired(db, &argv[1]);
                let mut added = 0i64;
                let mut changed = 0i64;
                let mut last_incr: Option<i64> = None;

                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::ZSet(z) => {
                            for (sc, member) in pairs {
                                if incr {
                                    let ns = z.incr_by(member, sc);
                                    last_incr = Some(ns);
                                    changed += 1;
                                } else {
                                    let (a, c, _) = z.add_with_opts(member, sc, opts);
                                    if a {
                                        added += 1;
                                    }
                                    if c {
                                        changed += 1;
                                    }
                                }
                            }
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                } else {
                    let mut z = ZSetData::default();
                    for (sc, member) in pairs {
                        if incr {
                            let ns = z.incr_by(member, sc);
                            last_incr = Some(ns);
                            changed += 1;
                        } else {
                            let (a, c, _) = z.add_with_opts(member, sc, opts);
                            if a {
                                added += 1;
                            }
                            if c {
                                changed += 1;
                            }
                        }
                    }
                    if !z.is_empty() {
                        self.ks.insert_entry(db, argv[1].clone(), Value::ZSet(z), None);
                    }
                }
                if incr {
                    match last_incr {
                        Some(v) => (vec![RespValue::Double(format_score(v))], true),
                        None => (vec![RespValue::Null], false),
                    }
                } else {
                    (vec![RespValue::Integer(if opts.ch { changed } else { added })], changed > 0)
                }
            }
            "ZREM" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut removed = 0i64;
                let mut empty = false;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::ZSet(z) => {
                            for m in &argv[2..] {
                                if z.remove(m) {
                                    removed += 1;
                                }
                            }
                            empty = z.is_empty();
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                }
                if empty {
                    self.ks.remove(db, &argv[1]);
                }
                (vec![RespValue::Integer(removed)], removed > 0)
            }
            "ZSCORE" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Null], false),
                    Some(e) => match &e.value {
                        Value::ZSet(z) => match z.score(&argv[2]) {
                            Some(sc) => (vec![RespValue::Double(format_score(sc))], false),
                            None => (vec![RespValue::Null], false),
                        },
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "ZMSCORE" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Array(vec![RespValue::Null; argv.len() - 2])], false),
                    Some(e) => match &e.value {
                        Value::ZSet(z) => (
                            vec![RespValue::Array(
                                argv[2..]
                                    .iter()
                                    .map(|m| match z.score(m) {
                                        Some(sc) => RespValue::Double(format_score(sc)),
                                        None => RespValue::Null,
                                    })
                                    .collect(),
                            )],
                            false,
                        ),
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "ZRANK" | "ZREVRANK" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Null], false),
                    Some(e) => match &e.value {
                        Value::ZSet(z) => match z.rank(&argv[2], cmd == "ZREVRANK") {
                            Some(r) => (vec![RespValue::Integer(r as i64)], false),
                            None => (vec![RespValue::Null], false),
                        },
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "ZCARD" => match self.ks.get(db, &argv[1]) {
                None => (vec![RespValue::Integer(0)], false),
                Some(e) => match &e.value {
                    Value::ZSet(z) => (vec![RespValue::Integer(z.len() as i64)], false),
                    _ => (vec![wrong_type()], false),
                },
            },
            "ZINCRBY" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let Ok(delta) = parse_score(&String::from_utf8_lossy(&argv[2])) else {
                    return (vec![RespValue::err("ERR value is not a valid float")], false);
                };
                self.ks.purge_if_expired(db, &argv[1]);
                let next = if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::ZSet(z) => z.incr_by(argv[3].clone(), delta),
                        _ => return (vec![wrong_type()], false),
                    }
                } else {
                    let mut z = ZSetData::default();
                    let ns = z.incr_by(argv[3].clone(), delta);
                    self.ks.insert_entry(db, argv[1].clone(), Value::ZSet(z), None);
                    ns
                };
                (vec![RespValue::Double(format_score(next))], true)
            }
            "ZRANGE" | "ZREVRANGE" | "ZRANGEBYSCORE" | "ZREVRANGEBYSCORE" => {
                if argv.len() < 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut rev = cmd == "ZREVRANGE" || cmd == "ZREVRANGEBYSCORE";
                let mut by_score = cmd == "ZRANGEBYSCORE" || cmd == "ZREVRANGEBYSCORE";
                let mut with_scores = false;
                let mut offset = 0usize;
                let mut count: Option<usize> = None;

                let mut i = 4usize;
                while i < argv.len() {
                    match arg_upper(&argv[i]).as_str() {
                        "BYSCORE" => {
                            by_score = true;
                            i += 1;
                        }
                        "REV" => {
                            rev = true;
                            i += 1;
                        }
                        "WITHSCORES" => {
                            with_scores = true;
                            i += 1;
                        }
                        "LIMIT" if i + 2 < argv.len() => {
                            offset = parse_i64(&argv[i + 1]).unwrap_or(0).max(0) as usize;
                            let c = parse_i64(&argv[i + 2]).unwrap_or(-1);
                            count = if c < 0 { None } else { Some(c as usize) };
                            i += 3;
                        }
                        _ => i += 1,
                    }
                }

                let rows = match self.ks.get(db, &argv[1]) {
                    None => Vec::new(),
                    Some(e) => match &e.value {
                        Value::ZSet(z) => {
                            if by_score {
                                let (min_raw, max_raw) = if rev {
                                    (&argv[3], &argv[2])
                                } else {
                                    (&argv[2], &argv[3])
                                };
                                let (Ok(min_b), Ok(max_b)) = (
                                    ScoreBound::parse(&String::from_utf8_lossy(min_raw)),
                                    ScoreBound::parse(&String::from_utf8_lossy(max_raw)),
                                ) else {
                                    return (vec![RespValue::err("ERR min or max is not a float")], false);
                                };
                                z.range_by_score(min_b, max_b, rev, offset, count)
                            } else {
                                let (Ok(s), Ok(e_i)) = (parse_i64(&argv[2]), parse_i64(&argv[3])) else {
                                    return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
                                };
                                z.range_by_rank(s, e_i, rev)
                            }
                        }
                        _ => return (vec![wrong_type()], false),
                    },
                };
                let mut out = Vec::new();
                for (m, sc) in rows {
                    out.push(RespValue::BulkString(m));
                    if with_scores {
                        out.push(RespValue::Double(format_score(sc)));
                    }
                }
                (vec![RespValue::Array(out)], false)
            }
            "ZCOUNT" => {
                if argv.len() != 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let (Ok(min_b), Ok(max_b)) = (
                    ScoreBound::parse(&String::from_utf8_lossy(&argv[2])),
                    ScoreBound::parse(&String::from_utf8_lossy(&argv[3])),
                ) else {
                    return (vec![RespValue::err("ERR min or max is not a float")], false);
                };
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Integer(0)], false),
                    Some(e) => match &e.value {
                        Value::ZSet(z) => (vec![RespValue::Integer(z.count_by_score(min_b, max_b) as i64)], false),
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "ZPOPMIN" | "ZPOPMAX" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let n = argv
                    .get(2)
                    .and_then(|a| parse_i64(a).ok())
                    .unwrap_or(1)
                    .max(0) as usize;
                let mut popped = Vec::new();
                let mut empty = false;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::ZSet(z) => {
                            popped = z.pop_extremes(n, cmd == "ZPOPMAX");
                            empty = z.is_empty();
                        }
                        _ => return (vec![wrong_type()], false),
                    }
                }
                if empty {
                    self.ks.remove(db, &argv[1]);
                }
                let mut out = Vec::new();
                for (m, sc) in &popped {
                    out.push(RespValue::BulkString(m.clone()));
                    out.push(RespValue::Double(format_score(*sc)));
                }
                (vec![RespValue::Array(out)], !popped.is_empty())
            }
            "ZSCAN" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let pat = parse_match_opt(&argv[3..]);
                let mut items = Vec::new();
                if let Some(e) = self.ks.get(db, &argv[1]) {
                    if let Value::ZSet(z) = &e.value {
                        for (sc, m) in &z.ordered {
                            if match_glob(pat, m) {
                                items.push(RespValue::BulkString(m.clone()));
                                items.push(RespValue::Double(format_score(*sc)));
                            }
                        }
                    } else {
                        return (vec![wrong_type()], false);
                    }
                }
                (
                    vec![RespValue::Array(vec![
                        RespValue::bulk_str("0"),
                        RespValue::Array(items),
                    ])],
                    false,
                )
            }
            _ => unreachable!(),
        }
    }

    fn cmd_stream(&mut self, db: usize, cmd: &str, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        match cmd {
            "XADD" => {
                if argv.len() < 5 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut i = 2usize;
                let mut maxlen: Option<usize> = None;
                while i < argv.len() {
                    let up = arg_upper(&argv[i]);
                    if up == "MAXLEN" {
                        i += 1;
                        if i < argv.len() && (argv[i] == b"~" || argv[i] == b"=") {
                            i += 1;
                        }
                        if i < argv.len() {
                            maxlen = parse_i64(&argv[i]).ok().map(|v| v.max(0) as usize);
                            i += 1;
                        }
                    } else if up == "NOMKSTREAM" {
                        i += 1;
                    } else {
                        break;
                    }
                }
                if i >= argv.len() || (argv.len() - i - 1) == 0 || (argv.len() - i - 1) % 2 != 0 {
                    return (vec![RespValue::err("ERR wrong number of arguments for 'xadd' command")], false);
                }
                let id_str = String::from_utf8_lossy(&argv[i]).into_owned();
                let mut fields = Vec::new();
                for pair in argv[i + 1..].chunks_exact(2) {
                    fields.push((pair[0].clone(), pair[1].clone()));
                }
                let now_ms = self.ks.now_ms;
                self.ks.purge_if_expired(db, &argv[1]);
                let added_id = if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Stream(st) => match st.add(&id_str, fields, now_ms, maxlen) {
                            Ok(id) => id,
                            Err(e) => return (vec![RespValue::err(e)], false),
                        },
                        _ => return (vec![wrong_type()], false),
                    }
                } else {
                    let mut st = StreamData::default();
                    let id = match st.add(&id_str, fields, now_ms, maxlen) {
                        Ok(id) => id,
                        Err(e) => return (vec![RespValue::err(e)], false),
                    };
                    self.ks.insert_entry(db, argv[1].clone(), Value::Stream(st), None);
                    id
                };
                (vec![RespValue::bulk_str(&added_id.format_id())], true)
            }
            "XLEN" => match self.ks.get(db, &argv[1]) {
                None => (vec![RespValue::Integer(0)], false),
                Some(e) => match &e.value {
                    Value::Stream(st) => (vec![RespValue::Integer(st.entries.len() as i64)], false),
                    _ => (vec![wrong_type()], false),
                },
            },
            "XRANGE" | "XREVRANGE" => {
                if argv.len() < 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let rev = cmd == "XREVRANGE";
                let (s_arg, e_arg) = if rev { (&argv[3], &argv[2]) } else { (&argv[2], &argv[3]) };
                let (Ok(start), Ok(end)) = (
                    StreamId::parse_range_bound(&String::from_utf8_lossy(s_arg), false),
                    StreamId::parse_range_bound(&String::from_utf8_lossy(e_arg), true),
                ) else {
                    return (vec![RespValue::err("ERR Invalid stream ID")], false);
                };
                let count = if argv.len() >= 6 && arg_upper(&argv[4]) == "COUNT" {
                    parse_i64(&argv[5]).ok().map(|v| v.max(0) as usize)
                } else {
                    None
                };
                match self.ks.get(db, &argv[1]) {
                    None => (vec![RespValue::Array(Vec::new())], false),
                    Some(e) => match &e.value {
                        Value::Stream(st) => {
                            let entries = st.range(start, end, count, rev);
                            (vec![encode_stream_entries(&entries)], false)
                        }
                        _ => (vec![wrong_type()], false),
                    },
                }
            }
            "XDEL" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut ids = Vec::new();
                for a in &argv[2..] {
                    if let Ok(id) = StreamId::parse_exact(&String::from_utf8_lossy(a)) {
                        ids.push(id);
                    }
                }
                let mut del = 0usize;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Stream(st) => del = st.delete_ids(&ids),
                        _ => return (vec![wrong_type()], false),
                    }
                }
                (vec![RespValue::Integer(del as i64)], del > 0)
            }
            "XTRIM" => {
                if argv.len() < 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut idx = 2usize;
                if arg_upper(&argv[idx]) == "MAXLEN" {
                    idx += 1;
                }
                if idx < argv.len() && (argv[idx] == b"~" || argv[idx] == b"=") {
                    idx += 1;
                }
                let Ok(max) = argv.get(idx).map(|a| parse_i64(a)).unwrap_or(Err(String::new())) else {
                    return (vec![RespValue::err("ERR syntax error")], false);
                };
                let mut trimmed = 0usize;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Stream(st) => trimmed = st.trim(max.max(0) as usize),
                        _ => return (vec![wrong_type()], false),
                    }
                }
                (vec![RespValue::Integer(trimmed as i64)], trimmed > 0)
            }
            "XREAD" => {
                let mut count: Option<usize> = None;
                let mut i = 1usize;
                while i < argv.len() {
                    match arg_upper(&argv[i]).as_str() {
                        "COUNT" if i + 1 < argv.len() => {
                            count = parse_i64(&argv[i + 1]).ok().map(|v| v.max(0) as usize);
                            i += 2;
                        }
                        "BLOCK" if i + 1 < argv.len() => {
                            i += 2;
                        }
                        "STREAMS" => {
                            i += 1;
                            break;
                        }
                        _ => return (vec![RespValue::err("ERR syntax error")], false),
                    }
                }
                let rem = &argv[i..];
                if rem.is_empty() || rem.len() % 2 != 0 {
                    return (vec![RespValue::err("ERR Unbalanced XREAD list of streams")], false);
                }
                let half = rem.len() / 2;
                let keys = &rem[..half];
                let ids = &rem[half..];
                let mut result = Vec::new();
                for (k, raw_id) in keys.iter().zip(ids.iter()) {
                    let id_s = String::from_utf8_lossy(raw_id);
                    let after = if id_s == "$" {
                        StreamId::MAX
                    } else {
                        match StreamId::parse_exact(&id_s) {
                            Ok(v) => v,
                            Err(e) => return (vec![RespValue::err(e)], false),
                        }
                    };
                    if let Some(e) = self.ks.get(db, k) {
                        if let Value::Stream(st) = &e.value {
                            let mut matched: Vec<StreamEntry> = st
                                .entries
                                .iter()
                                .filter(|ent| ent.id > after)
                                .cloned()
                                .collect();
                            if let Some(c) = count {
                                matched.truncate(c);
                            }
                            if !matched.is_empty() {
                                result.push(RespValue::Array(vec![
                                    RespValue::BulkString(k.clone()),
                                    encode_stream_entries(&matched),
                                ]));
                            }
                        } else {
                            return (vec![wrong_type()], false);
                        }
                    }
                }
                if result.is_empty() {
                    (vec![RespValue::NullArray], false)
                } else {
                    (vec![RespValue::Array(result)], false)
                }
            }
            "XGROUP" => {
                if argv.len() < 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let sub = arg_upper(&argv[1]);
                match sub.as_str() {
                    "CREATE" if argv.len() >= 5 => {
                        let key = &argv[2];
                        let group = String::from_utf8_lossy(&argv[3]).into_owned();
                        let start_id = String::from_utf8_lossy(&argv[4]).into_owned();
                        let mkstream = argv[5..].iter().any(|a| arg_upper(a) == "MKSTREAM");
                        self.ks.purge_if_expired(db, key);
                        if !self.ks.dbs[db].entries.contains_key(key) {
                            if mkstream {
                                self.ks.insert_entry(
                                    db,
                                    key.clone(),
                                    Value::Stream(StreamData::default()),
                                    None,
                                );
                            } else {
                                return (
                                    vec![RespValue::err("ERR The XGROUP subcommand requires the key to exist. Note that for CREATE you may want to use the MKSTREAM option")],
                                    false,
                                );
                            }
                        }
                        if let Some(e) = self.ks.get_mut_for_write(db, key) {
                            match &mut e.value {
                                Value::Stream(st) => match st.create_group(&group, &start_id) {
                                    Ok(()) => (vec![RespValue::ok()], true),
                                    Err(e) => (vec![RespValue::err(e)], false),
                                },
                                _ => (vec![wrong_type()], false),
                            }
                        } else {
                            (vec![RespValue::err("ERR no such key")], false)
                        }
                    }
                    "DESTROY" => {
                        let gname = String::from_utf8_lossy(&argv[3]).into_owned();
                        if let Some(e) = self.ks.get_mut_for_write(db, &argv[2]) {
                            match &mut e.value {
                                Value::Stream(st) => {
                                    let ok = st.groups.remove(&gname).is_some();
                                    (vec![RespValue::Integer(i64::from(ok))], ok)
                                }
                                _ => (vec![wrong_type()], false),
                            }
                        } else {
                            (vec![RespValue::Integer(0)], false)
                        }
                    }
                    _ => (vec![RespValue::err("ERR unknown XGROUP subcommand")], false),
                }
            }
            "XREADGROUP" => {
                if argv.len() < 7 || arg_upper(&argv[1]) != "GROUP" {
                    return (vec![wrong_arity(cmd)], false);
                }
                let group = String::from_utf8_lossy(&argv[2]).into_owned();
                let consumer = String::from_utf8_lossy(&argv[3]).into_owned();
                let mut count: Option<usize> = None;
                let mut noack = false;
                let mut i = 4usize;
                while i < argv.len() {
                    match arg_upper(&argv[i]).as_str() {
                        "COUNT" if i + 1 < argv.len() => {
                            count = parse_i64(&argv[i + 1]).ok().map(|v| v.max(0) as usize);
                            i += 2;
                        }
                        "BLOCK" if i + 1 < argv.len() => i += 2,
                        "NOACK" => {
                            noack = true;
                            i += 1;
                        }
                        "STREAMS" => {
                            i += 1;
                            break;
                        }
                        _ => return (vec![RespValue::err("ERR syntax error")], false),
                    }
                }
                let rem = &argv[i..];
                if rem.is_empty() || rem.len() % 2 != 0 {
                    return (vec![RespValue::err("ERR Unbalanced XREADGROUP list of streams")], false);
                }
                let half = rem.len() / 2;
                let keys = &rem[..half];
                let ids = &rem[half..];
                let now_ms = self.ks.now_ms;
                let mut out = Vec::new();
                for (k, raw_id) in keys.iter().zip(ids.iter()) {
                    let id_spec = String::from_utf8_lossy(raw_id).into_owned();
                    let Some(e) = self.ks.get_mut_for_write(db, k) else {
                        return (vec![RespValue::err(format!("NOGROUP No such key '{}' or consumer group '{group}'", String::from_utf8_lossy(k)))], false);
                    };
                    match &mut e.value {
                        Value::Stream(st) => match st.read_group(&group, &consumer, &id_spec, count, noack, now_ms) {
                            Ok(entries) => {
                                if !entries.is_empty() {
                                    out.push(RespValue::Array(vec![
                                        RespValue::BulkString(k.clone()),
                                        encode_stream_entries(&entries),
                                    ]));
                                }
                            }
                            Err(e) => return (vec![RespValue::err(e)], false),
                        },
                        _ => return (vec![wrong_type()], false),
                    }
                }
                if out.is_empty() {
                    (vec![RespValue::NullArray], false)
                } else {
                    (vec![RespValue::Array(out)], false)
                }
            }
            "XACK" => {
                if argv.len() < 4 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let group = String::from_utf8_lossy(&argv[2]).into_owned();
                let mut ids = Vec::new();
                for a in &argv[3..] {
                    if let Ok(id) = StreamId::parse_exact(&String::from_utf8_lossy(a)) {
                        ids.push(id);
                    }
                }
                let mut acked = 0usize;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::Stream(st) => acked = st.ack(&group, &ids),
                        _ => return (vec![wrong_type()], false),
                    }
                }
                (vec![RespValue::Integer(acked as i64)], false)
            }
            "XPENDING" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let group = String::from_utf8_lossy(&argv[2]).into_owned();
                match self.ks.get(db, &argv[1]) {
                    Some(e) => match &e.value {
                        Value::Stream(st) => match st.groups.get(&group) {
                            Some(g) => {
                                let min_id = g
                                    .pending
                                    .keys()
                                    .next()
                                    .map(|id| RespValue::bulk_str(&id.format_id()))
                                    .unwrap_or(RespValue::Null);
                                let max_id = g
                                    .pending
                                    .keys()
                                    .next_back()
                                    .map(|id| RespValue::bulk_str(&id.format_id()))
                                    .unwrap_or(RespValue::Null);
                                let consumers = g
                                    .consumers
                                    .iter()
                                    .filter(|(_, &cnt)| cnt > 0)
                                    .map(|(cname, &cnt)| {
                                        RespValue::Array(vec![
                                            RespValue::bulk_str(cname),
                                            RespValue::bulk_str(&format!("{cnt}")),
                                        ])
                                    })
                                    .collect();
                                (
                                    vec![RespValue::Array(vec![
                                        RespValue::Integer(g.pending.len() as i64),
                                        min_id,
                                        max_id,
                                        RespValue::Array(consumers),
                                    ])],
                                    false,
                                )
                            }
                            None => (vec![RespValue::err("NOGROUP No such consumer group")], false),
                        },
                        _ => (vec![wrong_type()], false),
                    },
                    None => (vec![RespValue::err("NOGROUP No such key")], false),
                }
            }
            "XINFO" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let sub = arg_upper(&argv[1]);
                match self.ks.get(db, &argv[2]) {
                    Some(e) => match &e.value {
                        Value::Stream(st) => {
                            if sub == "GROUPS" {
                                let groups = st
                                    .groups
                                    .values()
                                    .map(|g| {
                                        RespValue::Map(vec![
                                            (RespValue::bulk_str("name"), RespValue::bulk_str(&g.name)),
                                            (RespValue::bulk_str("consumers"), RespValue::Integer(g.consumers.len() as i64)),
                                            (RespValue::bulk_str("pending"), RespValue::Integer(g.pending.len() as i64)),
                                            (RespValue::bulk_str("last-delivered-id"), RespValue::bulk_str(&g.last_delivered_id.format_id())),
                                        ])
                                    })
                                    .collect();
                                (vec![RespValue::Array(groups)], false)
                            } else {
                                (
                                    vec![RespValue::Map(vec![
                                        (RespValue::bulk_str("length"), RespValue::Integer(st.entries.len() as i64)),
                                        (RespValue::bulk_str("groups"), RespValue::Integer(st.groups.len() as i64)),
                                        (RespValue::bulk_str("last-generated-id"), RespValue::bulk_str(&st.last_id.format_id())),
                                    ])],
                                    false,
                                )
                            }
                        }
                        _ => (vec![wrong_type()], false),
                    },
                    None => (vec![RespValue::err("ERR no such key")], false),
                }
            }
            _ => unreachable!(),
        }
    }

    fn cmd_hll(&mut self, db: usize, cmd: &str, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        match cmd {
            "PFADD" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                self.ks.purge_if_expired(db, &argv[1]);
                let mut changed = false;
                if let Some(e) = self.ks.get_mut_for_write(db, &argv[1]) {
                    match &mut e.value {
                        Value::HyperLogLog(h) => {
                            for elem in &argv[2..] {
                                if h.add(elem) {
                                    changed = true;
                                }
                            }
                        }
                        _ => return (vec![RespValue::err("WRONGTYPE Key is not a valid HyperLogLog string value.")], false),
                    }
                } else {
                    let mut h = HllRegisterSet::new();
                    for elem in &argv[2..] {
                        let _ = h.add(elem);
                    }
                    self.ks.insert_entry(db, argv[1].clone(), Value::HyperLogLog(h), None);
                    changed = true;
                }
                (vec![RespValue::Integer(i64::from(changed))], changed)
            }
            "PFCOUNT" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut sketches: Vec<HllRegisterSet> = Vec::new();
                for k in &argv[1..] {
                    match self.ks.get(db, k) {
                        None => {}
                        Some(e) => match &e.value {
                            Value::HyperLogLog(h) => sketches.push(h.clone()),
                            _ => return (vec![RespValue::err("WRONGTYPE Key is not a valid HyperLogLog string value.")], false),
                        },
                    }
                }
                let refs: Vec<&HllRegisterSet> = sketches.iter().collect();
                (vec![RespValue::Integer(HllRegisterSet::count_union(&refs) as i64)], false)
            }
            "PFMERGE" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let mut merged = HllRegisterSet::new();
                for k in &argv[1..] {
                    if let Some(e) = self.ks.get(db, k) {
                        match &e.value {
                            Value::HyperLogLog(h) => merged.merge_from(h),
                            _ => return (vec![RespValue::err("WRONGTYPE Key is not a valid HyperLogLog string value.")], false),
                        }
                    }
                }
                self.ks
                    .insert_entry(db, argv[1].clone(), Value::HyperLogLog(merged), None);
                (vec![RespValue::ok()], true)
            }
            "PFRESTORE" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                if let Some(h) = HllRegisterSet::from_bytes(&argv[2]) {
                    self.ks.insert_entry(db, argv[1].clone(), Value::HyperLogLog(h), None);
                    (vec![RespValue::ok()], true)
                } else {
                    (vec![RespValue::err("ERR invalid HLL payload")], false)
                }
            }
            _ => unreachable!(),
        }
    }

    fn cmd_pubsub(&mut self, client_id: u32, cmd: &str, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        match cmd {
            "PUBLISH" => {
                if argv.len() != 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let channel = String::from_utf8_lossy(&argv[1]).into_owned();
                let payload = &argv[2];
                let mut receivers = 0usize;
                for c in &mut self.clients {
                    if c.closed {
                        continue;
                    }
                    if c.sub_channels.contains(&channel) {
                        let push = RespValue::Push(vec![
                            RespValue::bulk_str("message"),
                            RespValue::bulk_str(&channel),
                            RespValue::BulkString(payload.clone()),
                        ]);
                        push.encode_into(&mut c.tx_buf, c.resp3);
                        receivers += 1;
                    }
                    let matched_pats: Vec<String> = c
                        .sub_patterns
                        .iter()
                        .filter(|p| match_glob(p.as_bytes(), channel.as_bytes()))
                        .cloned()
                        .collect();
                    for pat in matched_pats {
                        let push = RespValue::Push(vec![
                            RespValue::bulk_str("pmessage"),
                            RespValue::bulk_str(&pat),
                            RespValue::bulk_str(&channel),
                            RespValue::BulkString(payload.clone()),
                        ]);
                        push.encode_into(&mut c.tx_buf, c.resp3);
                        receivers += 1;
                    }
                }
                if self.pubsub_log.len() >= MAX_PUBSUB_LOG {
                    self.pubsub_log.pop_front();
                }
                self.pubsub_log.push_back(PubSubLogEntry {
                    channel,
                    payload: escape_bytes_preview(payload),
                    receivers,
                    ts_ms: self.ks.now_ms,
                });
                (vec![RespValue::Integer(receivers as i64)], false)
            }
            "SUBSCRIBE" | "PSUBSCRIBE" => {
                if argv.len() < 2 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let is_pat = cmd == "PSUBSCRIBE";
                let kind = if is_pat { "psubscribe" } else { "subscribe" };
                let mut frames = Vec::new();
                for ch_bytes in &argv[1..] {
                    let ch = String::from_utf8_lossy(ch_bytes).into_owned();
                    let count = if let Some(c) = self.client_mut(client_id) {
                        if is_pat {
                            c.sub_patterns.insert(ch.clone());
                        } else {
                            c.sub_channels.insert(ch.clone());
                        }
                        c.subscription_count()
                    } else {
                        0
                    };
                    frames.push(RespValue::Push(vec![
                        RespValue::bulk_str(kind),
                        RespValue::bulk_str(&ch),
                        RespValue::Integer(count as i64),
                    ]));
                }
                (frames, false)
            }
            "UNSUBSCRIBE" | "PUNSUBSCRIBE" => {
                let is_pat = cmd == "PUNSUBSCRIBE";
                let kind = if is_pat { "punsubscribe" } else { "unsubscribe" };
                let targets: Vec<String> = if argv.len() > 1 {
                    argv[1..]
                        .iter()
                        .map(|b| String::from_utf8_lossy(b).into_owned())
                        .collect()
                } else {
                    self.client(client_id)
                        .map(|c| {
                            if is_pat {
                                c.sub_patterns.iter().cloned().collect()
                            } else {
                                c.sub_channels.iter().cloned().collect()
                            }
                        })
                        .unwrap_or_default()
                };
                if targets.is_empty() {
                    let cnt = self.client(client_id).map(|c| c.subscription_count()).unwrap_or(0);
                    return (
                        vec![RespValue::Push(vec![
                            RespValue::bulk_str(kind),
                            RespValue::Null,
                            RespValue::Integer(cnt as i64),
                        ])],
                        false,
                    );
                }
                let mut frames = Vec::new();
                for ch in targets {
                    let cnt = if let Some(c) = self.client_mut(client_id) {
                        if is_pat {
                            c.sub_patterns.remove(&ch);
                        } else {
                            c.sub_channels.remove(&ch);
                        }
                        c.subscription_count()
                    } else {
                        0
                    };
                    frames.push(RespValue::Push(vec![
                        RespValue::bulk_str(kind),
                        RespValue::bulk_str(&ch),
                        RespValue::Integer(cnt as i64),
                    ]));
                }
                (frames, false)
            }
            "PUBSUB" => {
                let sub = argv.get(1).map(|a| arg_upper(a)).unwrap_or_default();
                match sub.as_str() {
                    "CHANNELS" => {
                        let pat = argv.get(2).map(Vec::as_slice).unwrap_or(b"*");
                        let mut set = BTreeSet::new();
                        for c in &self.clients {
                            for ch in &c.sub_channels {
                                if match_glob(pat, ch.as_bytes()) {
                                    set.insert(ch.clone());
                                }
                            }
                        }
                        (
                            vec![RespValue::Array(
                                set.into_iter().map(|s| RespValue::bulk_str(&s)).collect(),
                            )],
                            false,
                        )
                    }
                    "NUMSUB" => {
                        let mut out = Vec::new();
                        for ch_b in &argv[2..] {
                            let ch = String::from_utf8_lossy(ch_b).into_owned();
                            let n = self
                                .clients
                                .iter()
                                .filter(|c| c.sub_channels.contains(&ch))
                                .count() as i64;
                            out.push(RespValue::bulk_str(&ch));
                            out.push(RespValue::Integer(n));
                        }
                        (vec![RespValue::Array(out)], false)
                    }
                    "NUMPAT" => {
                        let n: usize = self.clients.iter().map(|c| c.sub_patterns.len()).sum();
                        (vec![RespValue::Integer(n as i64)], false)
                    }
                    _ => (vec![RespValue::err("ERR unknown PUBSUB subcommand")], false),
                }
            }
            _ => unreachable!(),
        }
    }

    fn cmd_script(&mut self, client_id: u32, cmd: &str, argv: &[Vec<u8>]) -> (Vec<RespValue>, bool) {
        match cmd {
            "SCRIPT" => {
                let sub = argv.get(1).map(|a| arg_upper(a)).unwrap_or_default();
                match sub.as_str() {
                    "LOAD" if argv.len() == 3 => {
                        let src = String::from_utf8_lossy(&argv[2]).into_owned();
                        let digest = sha1_hex(src.as_bytes());
                        self.scripts.insert(digest.clone(), src);
                        (vec![RespValue::bulk_str(&digest)], false)
                    }
                    "EXISTS" if argv.len() >= 3 => {
                        let res = argv[2..]
                            .iter()
                            .map(|h| {
                                let k = String::from_utf8_lossy(h).to_ascii_lowercase();
                                RespValue::Integer(i64::from(self.scripts.contains_key(&k)))
                            })
                            .collect();
                        (vec![RespValue::Array(res)], false)
                    }
                    "FLUSH" => {
                        self.scripts.clear();
                        (vec![RespValue::ok()], false)
                    }
                    "LIST" => {
                        let res = self
                            .scripts
                            .keys()
                            .map(|k| RespValue::bulk_str(k))
                            .collect();
                        (vec![RespValue::Array(res)], false)
                    }
                    _ => (vec![RespValue::err("ERR unknown SCRIPT subcommand")], false),
                }
            }
            "EVAL" | "EVALSHA" => {
                if argv.len() < 3 {
                    return (vec![wrong_arity(cmd)], false);
                }
                let src = if cmd == "EVAL" {
                    let s = String::from_utf8_lossy(&argv[1]).into_owned();
                    let sha = sha1_hex(s.as_bytes());
                    self.scripts.insert(sha, s.clone());
                    s
                } else {
                    let sha = String::from_utf8_lossy(&argv[1]).to_ascii_lowercase();
                    match self.scripts.get(&sha) {
                        Some(s) => s.clone(),
                        None => return (vec![RespValue::err("NOSCRIPT No matching script. Please use EVAL.")], false),
                    }
                };
                let Ok(numkeys) = parse_i64(&argv[2]) else {
                    return (vec![RespValue::err("ERR value is not an integer or out of range")], false);
                };
                if numkeys < 0 || (numkeys as usize) > argv.len().saturating_sub(3) {
                    return (vec![RespValue::err("ERR Number of keys can't be greater than number of args")], false);
                }
                let nk = numkeys as usize;
                let keys = argv[3..3 + nk].to_vec();
                let script_args = argv[3 + nk..].to_vec();
                let res = eval_lua_script(&src, &keys, &script_args, |inner_argv| {
                    let inner_cmd = inner_argv
                        .first()
                        .map(|a| arg_upper(a))
                        .unwrap_or_default();
                    let db = self.client(client_id).map(|c| c.db).unwrap_or(0);
                    let (mut reps, mutated) =
                        self.dispatch_immediate(client_id, &inner_cmd, &inner_argv);
                    if mutated {
                        self.record_aof(db, &inner_argv);
                    }
                    if reps.is_empty() {
                        RespValue::ok()
                    } else {
                        reps.remove(0)
                    }
                });
                match res {
                    Ok(v) => (vec![v], false), // inner redis.call already logged AOF mutations
                    Err(e) => (vec![RespValue::err(e)], false),
                }
            }
            _ => unreachable!(),
        }
    }

    pub fn build_info_string(&self) -> String {
        let mut s = String::new();
        s.push_str("# Server\r\n");
        s.push_str(&format!("redis_version:{SERVER_VERSION}\r\n"));
        s.push_str("redis_mode:standalone\r\n");
        s.push_str("os:FreeModOS x86_64\r\n");
        s.push_str("tcp_port:6379\r\n");
        s.push_str("# Clients\r\n");
        s.push_str(&format!("connected_clients:{}\r\n", self.clients.len()));
        s.push_str(&format!("maxclients:{MAX_CLIENTS}\r\n"));
        s.push_str("# Memory\r\n");
        s.push_str(&format!("used_memory:{}\r\n", self.ks.approx_memory_bytes()));
        s.push_str("# Persistence\r\n");
        s.push_str(&format!("aof_enabled:{}\r\n", u8::from(self.aof_enabled)));
        s.push_str(&format!("aof_current_size:{}\r\n", self.aof_buf.len()));
        s.push_str(&format!("aof_rewrites:{}\r\n", self.aof_rewrites));
        s.push_str(&format!("rdb_last_save_time:{}\r\n", self.last_save_ms / 1000));
        s.push_str(&format!("snapshot_crc32c:0x{:08x}\r\n", self.last_snap_crc));
        s.push_str("# Stats\r\n");
        s.push_str(&format!("total_connections_received:{}\r\n", self.total_connections));
        s.push_str(&format!("total_commands_processed:{}\r\n", self.total_commands));
        s.push_str(&format!("keyspace_hits:{}\r\n", self.ks.keyspace_hits));
        s.push_str(&format!("keyspace_misses:{}\r\n", self.ks.keyspace_misses));
        s.push_str(&format!("expired_keys:{}\r\n", self.ks.expired_keys));
        s.push_str(&format!("evicted_keys:{}\r\n", self.ks.evicted_keys));
        s.push_str(&format!("cached_scripts:{}\r\n", self.scripts.len()));
        s.push_str("# Keyspace\r\n");
        for i in 0..NUM_DBS {
            let keys = self.ks.db_size_peek(i);
            if keys > 0 {
                let exp = self.ks.expiring_keys_count(i);
                s.push_str(&format!("db{i}:keys={keys},expires={exp}\r\n"));
            }
        }
        s
    }

    /// Integer hit-rate percentage `0..=100` (zero float!).
    pub fn hit_rate_pct(&self) -> u64 {
        let total = self.ks.keyspace_hits + self.ks.keyspace_misses;
        if total == 0 {
            100
        } else {
            (self.ks.keyspace_hits * 100) / total
        }
    }
}

fn encode_stream_entries(entries: &[StreamEntry]) -> RespValue {
    RespValue::Array(
        entries
            .iter()
            .map(|e| {
                let mut flat = Vec::with_capacity(e.fields.len() * 2);
                for (k, v) in &e.fields {
                    flat.push(RespValue::BulkString(k.clone()));
                    flat.push(RespValue::BulkString(v.clone()));
                }
                RespValue::Array(vec![
                    RespValue::bulk_str(&e.id.format_id()),
                    RespValue::Array(flat),
                ])
            })
            .collect(),
    )
}

fn parse_match_opt<'a>(args: &'a [Vec<u8>]) -> &'a [u8] {
    let mut i = 0usize;
    while i + 1 < args.len() {
        if arg_upper(&args[i]) == "MATCH" {
            return &args[i + 1];
        }
        i += 1;
    }
    b"*"
}

fn arg_upper(b: &[u8]) -> String {
    String::from_utf8_lossy(b).to_ascii_uppercase()
}

fn parse_i64(b: &[u8]) -> Result<i64, String> {
    core::str::from_utf8(b)
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .ok_or_else(|| String::from("ERR value is not an integer or out of range"))
}

fn wrong_arity(cmd: &str) -> RespValue {
    RespValue::err(format!("ERR wrong number of arguments for '{cmd}' command"))
}

fn wrong_type() -> RespValue {
    RespValue::err("WRONGTYPE Operation against a key holding the wrong kind of value")
}
