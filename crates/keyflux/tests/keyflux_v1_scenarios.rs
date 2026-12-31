//! Comprehensive host unit & integration tests for KeyFlux v1.0.0.

use keyflux::{
    cli::{load_server_from_storage, run_cli, save_snapshot_to_storage, CliStorage, AOF_PATH, SNAP_PATH},
    engine::{AppEffect, KeyFluxState},
    layout::{Hit, TypeFilter, ViewTab, VISIBLE_CONSOLE_LINES, VISIBLE_KEYS, WIN_H, WIN_W},
    persist::{decode_snapshot, encode_snapshot, generate_aof_rewrite},
    resp::{encode_command_vecs, pop_resp_value, split_console_commands, RespValue},
    script::sha1_hex,
    semantic::{
        build_semantic_tree, build_semantic_tree_for_dispatch, handle_semantic_act, schema_json,
        COMMANDS, NODE_BTN_ADD_KEY, NODE_BTN_PS_PUBLISH, NODE_BTN_RUN, NODE_BTN_STRM_ACK,
        NODE_BTN_STRM_ADD, NODE_BTN_STRM_READ, NODE_CON_OUTPUT, NODE_DYNAMIC_BASE, NODE_INPUT_CMD,
        NODE_KEYS_SCROLL, NODE_PRESET_BASE, NODE_TAB_CONSOLE, NODE_TAB_KEYS, NODE_TAB_PERSIST,
        NODE_TAB_PUBSUB, NODE_TAB_SERVER,
    },
    server::RedisServer,
};
use app_semantic::{
    assert_logger_bounded_and_redacted, dispatch_action_logged, LogActor, LogKind, Role,
    SemanticAction, SemanticOutcome, CAP_SCROLL, NID_APP_CTL, SCHEMA_JSON_MAX,
};
use std::cell::RefCell;
use std::collections::BTreeMap;

struct MemStorage {
    files: RefCell<BTreeMap<String, Vec<u8>>>,
}

impl MemStorage {
    fn new() -> Self {
        Self {
            files: RefCell::new(BTreeMap::new()),
        }
    }
}

impl CliStorage for MemStorage {
    fn read_file(&self, path: &str) -> Option<Vec<u8>> {
        self.files.borrow().get(path).cloned()
    }
    fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        self.files.borrow_mut().insert(String::from(path), bytes.to_vec());
        Ok(())
    }
}

fn exec(srv: &mut RedisServer, cid: u32, cmd: &str) -> RespValue {
    let cmds = split_console_commands(cmd).expect("valid command syntax");
    let mut last = RespValue::Null;
    for argv in cmds {
        last = srv.exec_single(cid, argv);
    }
    last
}

#[test]
fn test_sha1_rfc3174_vectors() {
    assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    assert_eq!(
        sha1_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
    );
}

#[test]
fn test_resp2_and_resp3_pipelining_and_inline() {
    let mut srv = RedisServer::new_empty();
    let cid = srv.open_client(String::from("127.0.0.1:50001")).unwrap();

    // Send pipelined inline + multibulk commands in one byte buffer
    let mut wire = Vec::new();
    wire.extend_from_slice(b"PING\r\n");
    wire.extend_from_slice(&encode_command_vecs(&[b"HELLO".to_vec(), b"3".to_vec()]));
    wire.extend_from_slice(&encode_command_vecs(&[
        b"HSET".to_vec(),
        b"h1".to_vec(),
        b"k".to_vec(),
        b"v".to_vec(),
    ]));
    wire.extend_from_slice(&encode_command_vecs(&[b"HGETALL".to_vec(), b"h1".to_vec()]));
    srv.feed_client_bytes(cid, &wire);

    let mut tx = srv.client_mut(cid).unwrap().tx_buf.clone();
    assert_eq!(pop_resp_value(&mut tx).unwrap(), Some(RespValue::simple("PONG")));
    let hello = pop_resp_value(&mut tx).unwrap().unwrap();
    assert!(matches!(hello, RespValue::Map(_)));
    assert_eq!(pop_resp_value(&mut tx).unwrap(), Some(RespValue::Integer(1)));
    // In RESP3, HGETALL returns a true `%` Map!
    let hgetall = pop_resp_value(&mut tx).unwrap().unwrap();
    assert!(matches!(hgetall, RespValue::Map(_)));
}

#[test]
fn test_strings_ttl_expiration_and_numeric() {
    let mut srv = RedisServer::new_empty();
    assert_eq!(exec(&mut srv, 1, "SET lock:1 a NX PX 5000"), RespValue::ok());
    assert_eq!(exec(&mut srv, 1, "SET lock:1 b NX PX 5000"), RespValue::Null);
    assert_eq!(exec(&mut srv, 1, "SET lock:1 c XX GET KEEPTTL"), RespValue::bulk_str("a"));
    assert!(matches!(exec(&mut srv, 1, "PTTL lock:1"), RespValue::Integer(ms) if ms > 4000));

    // Advance clock past 5000ms -> lazy expiration removes key
    srv.ks.advance_clock_ms(6000);
    assert_eq!(exec(&mut srv, 1, "GET lock:1"), RespValue::Null);
    assert_eq!(exec(&mut srv, 1, "PTTL lock:1"), RespValue::Integer(-2));

    assert_eq!(exec(&mut srv, 1, "INCR ctr"), RespValue::Integer(1));
    assert_eq!(exec(&mut srv, 1, "INCRBY ctr 41"), RespValue::Integer(42));
    assert_eq!(exec(&mut srv, 1, "INCRBYFLOAT ctr 0.75"), RespValue::bulk_str("42.75"));
    assert_eq!(exec(&mut srv, 1, "APPEND msg hi"), RespValue::Integer(2));
    assert_eq!(exec(&mut srv, 1, "APPEND msg _there"), RespValue::Integer(8));
    assert_eq!(exec(&mut srv, 1, "GETRANGE msg 3 -1"), RespValue::bulk_str("there"));
}

#[test]
fn test_hash_list_set_zset() {
    let mut srv = RedisServer::new_empty();

    // Hash
    assert_eq!(exec(&mut srv, 1, "HSET u:1 name Alice score 10"), RespValue::Integer(2));
    assert_eq!(exec(&mut srv, 1, "HINCRBY u:1 score 5"), RespValue::Integer(15));
    assert_eq!(exec(&mut srv, 1, "HGET u:1 score"), RespValue::bulk_str("15"));

    // List + LMOVE
    assert_eq!(exec(&mut srv, 1, "RPUSH q a b c d"), RespValue::Integer(4));
    assert_eq!(exec(&mut srv, 1, "LPOP q"), RespValue::bulk_str("a"));
    assert_eq!(exec(&mut srv, 1, "LMOVE q q2 RIGHT LEFT"), RespValue::bulk_str("d"));
    assert_eq!(
        exec(&mut srv, 1, "LRANGE q 0 -1"),
        RespValue::Array(vec![RespValue::bulk_str("b"), RespValue::bulk_str("c")])
    );

    // Sets
    assert_eq!(exec(&mut srv, 1, "SADD s1 a b c"), RespValue::Integer(3));
    assert_eq!(exec(&mut srv, 1, "SADD s2 b c d"), RespValue::Integer(3));
    assert_eq!(
        exec(&mut srv, 1, "SINTER s1 s2"),
        RespValue::Set(vec![RespValue::bulk_str("b"), RespValue::bulk_str("c")])
    );
    assert_eq!(exec(&mut srv, 1, "SDIFFSTORE s3 s1 s2"), RespValue::Integer(1));
    assert_eq!(exec(&mut srv, 1, "SISMEMBER s3 a"), RespValue::Integer(1));

    // ZSet with fractional scores & exclusive bounds
    assert_eq!(exec(&mut srv, 1, "ZADD lb 10.5 alice 12.25 bob 10.5 carol 8.0 dave"), RespValue::Integer(4));
    assert_eq!(exec(&mut srv, 1, "ZSCORE lb bob"), RespValue::Double(String::from("12.25")));
    assert_eq!(exec(&mut srv, 1, "ZRANK lb dave"), RespValue::Integer(0));
    assert_eq!(exec(&mut srv, 1, "ZREVRANK lb bob"), RespValue::Integer(0));
    assert_eq!(exec(&mut srv, 1, "ZCOUNT lb (10.5 13"), RespValue::Integer(1));
    assert_eq!(exec(&mut srv, 1, "ZINCRBY lb 3.75 dave"), RespValue::Double(String::from("11.75")));
}

#[test]
fn test_streams_consumer_groups_and_xack() {
    let mut srv = RedisServer::new_empty();
    let id1 = exec(&mut srv, 1, "XADD tasks 1000-0 job build");
    let id2 = exec(&mut srv, 1, "XADD tasks 1001-0 job test");
    assert_eq!(id1, RespValue::bulk_str("1000-0"));
    assert_eq!(id2, RespValue::bulk_str("1001-0"));
    assert_eq!(exec(&mut srv, 1, "XLEN tasks"), RespValue::Integer(2));

    assert_eq!(exec(&mut srv, 1, "XGROUP CREATE tasks cg 0-0"), RespValue::ok());
    let batch = exec(&mut srv, 1, "XREADGROUP GROUP cg w1 COUNT 1 STREAMS tasks >");
    assert!(batch.format_pretty().contains("1000-0"));
    assert!(batch.format_pretty().contains("build"));

    let pend = exec(&mut srv, 1, "XPENDING tasks cg");
    if let RespValue::Array(items) = pend {
        assert_eq!(items[0], RespValue::Integer(1));
    } else {
        panic!("expected array from XPENDING");
    }

    assert_eq!(exec(&mut srv, 1, "XACK tasks cg 1000-0"), RespValue::Integer(1));
    let pend2 = exec(&mut srv, 1, "XPENDING tasks cg");
    if let RespValue::Array(items) = pend2 {
        assert_eq!(items[0], RespValue::Integer(0));
    }
}

#[test]
fn test_hyperloglog_accuracy_and_bitmaps() {
    let mut srv = RedisServer::new_empty();
    // Add 400 distinct items across 2 sketches with 100 overlap -> union = 300 distinct
    for i in 0..200 {
        let cmd = format!("PFADD h1 user-{i}");
        let _ = exec(&mut srv, 1, &cmd);
    }
    for i in 100..300 {
        let cmd = format!("PFADD h2 user-{i}");
        let _ = exec(&mut srv, 1, &cmd);
    }
    let c1 = match exec(&mut srv, 1, "PFCOUNT h1") {
        RespValue::Integer(n) => n,
        other => panic!("expected integer, got {other:?}"),
    };
    let union_c = match exec(&mut srv, 1, "PFCOUNT h1 h2") {
        RespValue::Integer(n) => n,
        other => panic!("expected integer, got {other:?}"),
    };
    assert!((175..=225).contains(&c1), "HLL single est {c1} out of expected range around 200");
    assert!((265..=335).contains(&union_c), "HLL union est {union_c} out of expected range around 300");

    assert_eq!(exec(&mut srv, 1, "PFMERGE h_merged h1 h2"), RespValue::ok());
    assert_eq!(exec(&mut srv, 1, "PFCOUNT h_merged"), RespValue::Integer(union_c));

    // Bitmaps
    assert_eq!(exec(&mut srv, 1, "SETBIT bm1 0 1"), RespValue::Integer(0));
    assert_eq!(exec(&mut srv, 1, "SETBIT bm1 7 1"), RespValue::Integer(0));
    assert_eq!(exec(&mut srv, 1, "SETBIT bm1 8 1"), RespValue::Integer(0));
    assert_eq!(exec(&mut srv, 1, "GETBIT bm1 7"), RespValue::Integer(1));
    assert_eq!(exec(&mut srv, 1, "BITCOUNT bm1"), RespValue::Integer(3));
    assert_eq!(exec(&mut srv, 1, "BITCOUNT bm1 0 0 BYTE"), RespValue::Integer(2));
    assert_eq!(exec(&mut srv, 1, "BITPOS bm1 1 1 1 BYTE"), RespValue::Integer(8));
    assert_eq!(exec(&mut srv, 1, "SETBIT bm2 7 1"), RespValue::Integer(0));
    assert_eq!(exec(&mut srv, 1, "BITOP AND bm_and bm1 bm2"), RespValue::Integer(2));
    assert_eq!(exec(&mut srv, 1, "BITCOUNT bm_and"), RespValue::Integer(1));
}

#[test]
fn test_lua_eval_evalsha_and_rate_limiter() {
    let mut srv = RedisServer::new_empty();
    let rate_lua = "local c = redis.call('INCR', KEYS[1]); if c == 1 then redis.call('PEXPIRE', KEYS[1], ARGV[1]) end; if c > tonumber(ARGV[2]) then return 0 else return c end";
    let sha = sha1_hex(rate_lua.as_bytes());
    let loaded = srv.exec_single(
        1,
        vec![b"SCRIPT".to_vec(), b"LOAD".to_vec(), rate_lua.as_bytes().to_vec()],
    );
    assert_eq!(loaded, RespValue::bulk_str(&sha));

    let call = |s: &mut RedisServer| {
        s.exec_single(
            1,
            vec![
                b"EVALSHA".to_vec(),
                sha.as_bytes().to_vec(),
                b"1".to_vec(),
                b"rl:ip1".to_vec(),
                b"10000".to_vec(),
                b"2".to_vec(),
            ],
        )
    };
    assert_eq!(call(&mut srv), RespValue::Integer(1));
    assert_eq!(call(&mut srv), RespValue::Integer(2));
    assert_eq!(call(&mut srv), RespValue::Integer(0)); // rate-limited on 3rd request!

    // Runaway loop protection
    let bad = srv.exec_single(
        1,
        vec![b"EVAL".to_vec(), b"while true do local x = 1 end".to_vec(), b"0".to_vec()],
    );
    assert!(bad.is_error());
}

#[test]
fn test_watch_multi_exec_and_pubsub_push() {
    let mut srv = RedisServer::new_empty();
    let c2 = srv.open_client(String::from("peer:2")).unwrap();

    // Successful MULTI/EXEC
    assert_eq!(exec(&mut srv, 1, "SET acct 100"), RespValue::ok());
    assert_eq!(exec(&mut srv, 1, "WATCH acct"), RespValue::ok());
    assert_eq!(exec(&mut srv, 1, "MULTI"), RespValue::ok());
    assert_eq!(exec(&mut srv, 1, "INCRBY acct 25"), RespValue::queued());
    assert_eq!(exec(&mut srv, 1, "GET acct"), RespValue::queued());
    let res = exec(&mut srv, 1, "EXEC");
    assert_eq!(
        res,
        RespValue::Array(vec![RespValue::Integer(125), RespValue::bulk_str("125")])
    );

    // Contended WATCH aborts EXEC cleanly
    assert_eq!(exec(&mut srv, 1, "WATCH acct"), RespValue::ok());
    assert_eq!(exec(&mut srv, c2, "DECRBY acct 5"), RespValue::Integer(120));
    assert_eq!(exec(&mut srv, 1, "MULTI"), RespValue::ok());
    assert_eq!(exec(&mut srv, 1, "SET acct 999"), RespValue::queued());
    assert_eq!(exec(&mut srv, 1, "EXEC"), RespValue::NullArray);
    assert_eq!(exec(&mut srv, 1, "GET acct"), RespValue::bulk_str("120"));

    // Pattern Pub/Sub live push delivery to c2 tx_buf
    let _ = exec(&mut srv, c2, "PSUBSCRIBE jobs:*");
    srv.client_mut(c2).unwrap().tx_buf.clear();
    assert_eq!(exec(&mut srv, 1, "PUBLISH jobs:build green"), RespValue::Integer(1));
    let mut rx2 = srv.client_mut(c2).unwrap().tx_buf.clone();
    let msg = pop_resp_value(&mut rx2).unwrap().unwrap();
    assert!(msg.format_pretty().contains("pmessage"));
    assert!(msg.format_pretty().contains("jobs:build"));
    assert!(msg.format_pretty().contains("green"));
}

#[test]
fn test_snapshot_crc32c_and_aof_crash_recovery() {
    let srv = RedisServer::starter();
    let snap = encode_snapshot(&srv.ks);
    let (restored_ks, crc) = decode_snapshot(&snap).expect("valid KFSNAP01");
    assert_ne!(crc, 0);
    assert_eq!(restored_ks.total_keys(), srv.ks.total_keys());

    // Flip 1 bit in payload -> CRC32C MUST reject!
    let mut corrupted = snap.clone();
    let last = corrupted.len() - 1;
    corrupted[last] ^= 0x01;
    assert!(decode_snapshot(&corrupted).is_err());

    // AOF rewrite + truncated trailing bytes recovery
    let mut aof = generate_aof_rewrite(&srv.ks);
    aof.extend_from_slice(b"*3\r\n$3\r\nSET\r\n$4\r\nhalf"); // simulated power loss mid-write
    let mut srv2 = RedisServer::new_empty();
    let (applied, trunc) = srv2.replay_aof_bytes(&aof);
    assert!(applied >= 10);
    assert!(trunc > 0);
    assert_eq!(srv2.ks.total_keys(), srv.ks.total_keys());
    assert_eq!(exec(&mut srv2, 1, "GET app:version"), RespValue::bulk_str("KeyFlux 1.0.0 (RESP2/RESP3)"));
    assert_eq!(exec(&mut srv2, 1, "XLEN stream:agent_events"), RespValue::Integer(3));
}

#[test]
fn test_gui_state_and_semantic_tree_all_5_tabs() {
    let srv = RedisServer::starter();
    let mut st = KeyFluxState::new(srv, String::from("Boot OK"));

    // Verify every single tab stays well below MAX_NODES = 96
    for (tab, tab_node) in [
        (ViewTab::KeyExplorer, NODE_TAB_KEYS),
        (ViewTab::RespConsole, NODE_TAB_CONSOLE),
        (ViewTab::PubSubStreams, NODE_TAB_PUBSUB),
        (ViewTab::Server6379, NODE_TAB_SERVER),
        (ViewTab::PersistStats, NODE_TAB_PERSIST),
    ] {
        assert_eq!(
            handle_semantic_act(&mut st, tab_node, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, tab);
        let tree = build_semantic_tree(&st);
        assert!(
            tree.nodes().len() <= 60,
            "Tab {tab:?} has {} semantic nodes (> 60)",
            tree.nodes().len()
        );
    }

    // Exercise semantic actions across tabs
    assert_eq!(handle_semantic_act(&mut st, NODE_TAB_KEYS, SemanticAction::Invoke), SemanticOutcome::Ok);
    let before = st.key_rows.len();
    assert_eq!(handle_semantic_act(&mut st, NODE_BTN_ADD_KEY, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(st.key_rows.len(), before + 1);

    // Console SetValue + Run
    assert_eq!(handle_semantic_act(&mut st, NODE_TAB_CONSOLE, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(
        handle_semantic_act(&mut st, NODE_INPUT_CMD, SemanticAction::SetValue("SET sem:ok yes; GET sem:ok")),
        SemanticOutcome::Ok
    );
    assert_eq!(handle_semantic_act(&mut st, NODE_BTN_RUN, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert!(st.console_lines.iter().any(|l| l.contains("\"yes\"")));

    // Preset execution
    assert_eq!(handle_semantic_act(&mut st, NODE_PRESET_BASE + 3, SemanticAction::Invoke), SemanticOutcome::Ok);

    // Pub/Sub & Streams actions
    assert_eq!(handle_semantic_act(&mut st, NODE_TAB_PUBSUB, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut st, NODE_BTN_PS_PUBLISH, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut st, NODE_BTN_STRM_ADD, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut st, NODE_BTN_STRM_READ, SemanticAction::Invoke), SemanticOutcome::Ok);
    assert_eq!(handle_semantic_act(&mut st, NODE_BTN_STRM_ACK, SemanticAction::Invoke), SemanticOutcome::Ok);
}

#[test]
fn test_cli_persistence_end_to_end() {
    let storage = MemStorage::new();
    let r1 = run_cli(&["exec".into(), "SET cli:hello world".into()], &storage);
    assert_eq!(r1.exit_code, 0);
    let r2 = run_cli(&["exec".into(), "GET cli:hello".into()], &storage);
    assert_eq!(r2.exit_code, 0);
    assert!(r2.stdout.contains("\"world\""));

    let r3 = run_cli(&["save".into()], &storage);
    assert_eq!(r3.exit_code, 0);
    assert!(r3.stdout.contains("KFSNAP01"));

    let (mut srv, note) = load_server_from_storage(&storage, SNAP_PATH, AOF_PATH);
    assert!(note.contains("snapshot"));
    assert_eq!(exec(&mut srv, 1, "GET cli:hello"), RespValue::bulk_str("world"));

    // Verify clean checkpoint avoids double replay
    let _ = save_snapshot_to_storage(&storage, &mut srv, SNAP_PATH, AOF_PATH);
    let r_self = run_cli(&["self-test".into()], &storage);
    assert_eq!(r_self.exit_code, 0, "self-test failed: {}", r_self.stdout);
    assert!(r_self.stdout.contains("PASS keyflux self-test"));
}

/// Strict zero-dependency JSON parser for verifying `schema_json` and `semantic.schema.json`.
fn validate_json_strict(s: &str) -> Result<(), String> {
    struct Parser<'a> {
        b: &'a [u8],
        i: usize,
    }
    impl<'a> Parser<'a> {
        fn ws(&mut self) {
            while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
                self.i += 1;
            }
        }
        fn peek(&self) -> Option<u8> {
            self.b.get(self.i).copied()
        }
        fn value(&mut self) -> Result<(), String> {
            self.ws();
            match self.peek() {
                Some(b'{') => self.object(),
                Some(b'[') => self.array(),
                Some(b'"') => self.string(),
                Some(b'0'..=b'9' | b'-') => self.number(),
                Some(b't') if self.b[self.i..].starts_with(b"true") => {
                    self.i += 4;
                    Ok(())
                }
                Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                    self.i += 5;
                    Ok(())
                }
                Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                    self.i += 4;
                    Ok(())
                }
                other => Err(format!("unexpected {:?} at {}", other, self.i)),
            }
        }
        fn object(&mut self) -> Result<(), String> {
            self.i += 1;
            self.ws();
            if self.peek() == Some(b'}') {
                self.i += 1;
                return Ok(());
            }
            loop {
                self.ws();
                self.string()?;
                self.ws();
                if self.peek() != Some(b':') {
                    return Err(format!("expected ':' at {}", self.i));
                }
                self.i += 1;
                self.value()?;
                self.ws();
                match self.peek() {
                    Some(b',') => self.i += 1,
                    Some(b'}') => {
                        self.i += 1;
                        return Ok(());
                    }
                    other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
                }
            }
        }
        fn array(&mut self) -> Result<(), String> {
            self.i += 1;
            self.ws();
            if self.peek() == Some(b']') {
                self.i += 1;
                return Ok(());
            }
            loop {
                self.value()?;
                self.ws();
                match self.peek() {
                    Some(b',') => self.i += 1,
                    Some(b']') => {
                        self.i += 1;
                        return Ok(());
                    }
                    other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                }
            }
        }
        fn string(&mut self) -> Result<(), String> {
            if self.peek() != Some(b'"') {
                return Err(format!("expected '\"' at {}", self.i));
            }
            self.i += 1;
            while self.i < self.b.len() {
                match self.b[self.i] {
                    b'"' => {
                        self.i += 1;
                        return Ok(());
                    }
                    b'\\' => {
                        self.i += 1;
                        match self.peek() {
                            Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                self.i += 1;
                            }
                            Some(b'u') => {
                                self.i += 1;
                                if self.i + 4 > self.b.len()
                                    || !self.b[self.i..self.i + 4]
                                        .iter()
                                        .all(|c| c.is_ascii_hexdigit())
                                {
                                    return Err(format!("bad \\u escape at {}", self.i));
                                }
                                self.i += 4;
                            }
                            other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                        }
                    }
                    c if c < 0x20 => {
                        return Err(format!("unescaped control byte {} at {}", c, self.i));
                    }
                    _ => self.i += 1,
                }
            }
            Err(String::from("unterminated string"))
        }
        fn number(&mut self) -> Result<(), String> {
            if self.peek() == Some(b'-') {
                self.i += 1;
            }
            let start = self.i;
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
            if self.i == start {
                return Err(format!("bad number at {}", self.i));
            }
            Ok(())
        }
    }
    let mut p = Parser { b: s.as_bytes(), i: 0 };
    p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err(format!("trailing bytes at {}", p.i));
    }
    Ok(())
}

fn rects_overlap(a: gui_core::Rect, b: gui_core::Rect) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

#[test]
fn test_semantic_v3_assert_valid_all_5_tabs_and_hierarchy() {
    let srv = RedisServer::starter();
    let mut st = KeyFluxState::new(srv, String::from("Boot OK"));

    for (tab, slug) in [
        (ViewTab::KeyExplorer, "keys"),
        (ViewTab::RespConsole, "console"),
        (ViewTab::PubSubStreams, "pubsub"),
        (ViewTab::Server6379, "server"),
        (ViewTab::PersistStats, "persist"),
    ] {
        let cmd = format!("tab {slug}");
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(&cmd)),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, tab);

        let tree = build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);

        // Verify NID_APP_CTL is unique id=1, Role::Command, labeled, non-overlapping.
        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "KeyFlux Control");
        assert!(ctl.value.contains(&format!("tab={slug}")));
        for other in tree.nodes() {
            if other.id != NID_APP_CTL {
                assert!(
                    !rects_overlap(ctl.rect, other.rect),
                    "NID_APP_CTL rect {:?} overlaps node {} ('{}') rect {:?} on tab {:?}",
                    ctl.rect, other.id, other.label, other.rect, tab
                );
            }
        }

        // Verify ScrollArea containers and parent_id hierarchy on Tabs 1 & 2.
        if tab == ViewTab::KeyExplorer {
            let sa = tree.find(NODE_KEYS_SCROLL).expect("NODE_KEYS_SCROLL missing");
            assert_eq!(sa.role, Role::ScrollArea);
            assert_ne!(sa.states & CAP_SCROLL, 0);
            let row0 = tree.find(NODE_DYNAMIC_BASE).expect("first key row missing");
            assert_eq!(row0.parent_id, NODE_KEYS_SCROLL);
        }
        if tab == ViewTab::RespConsole {
            let sa = tree.find(NODE_CON_OUTPUT).expect("NODE_CON_OUTPUT missing");
            assert_eq!(sa.role, Role::ScrollArea);
            assert_ne!(sa.states & CAP_SCROLL, 0);
            let row0 = tree.find(NODE_DYNAMIC_BASE).expect("first console line missing");
            assert_eq!(row0.parent_id, NODE_CON_OUTPUT);
        }

        // Verify schema_json on every tab is strictly valid JSON <= 8 KiB.
        let js = schema_json(&st);
        assert!(
            js.len() <= SCHEMA_JSON_MAX,
            "schema_json on {tab:?} exceeded 8 KiB: {} bytes",
            js.len()
        );
        validate_json_strict(&js).expect("schema_json must be valid JSON");
        assert!(js.contains("\"app_id\":\"keyflux\""));
        assert!(js.contains("\"version\":\"1.0.0\""));
        assert!(js.contains("\"id\":1,\"role\":\"command\",\"label\":\"KeyFlux Control\""));
        for spec in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", spec.verb);
            assert!(
                js.contains(&needle),
                "schema_json missing command verb '{}'",
                spec.verb
            );
        }
    }
}

#[test]
fn test_semantic_v3_app_control_all_commands_and_scrolling() {
    let srv = RedisServer::starter();
    let mut st = KeyFluxState::new(srv, String::from("Boot OK"));

    // 1. Tab switching via Command AND SetValue fallback on NID_APP_CTL
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("tab server")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.tab, ViewTab::Server6379);
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab bogus")),
        SemanticOutcome::Unsupported
    );

    // 2. exec <RESP_COMMAND...> works from ANY tab without switching tabs
    assert_eq!(
        handle_semantic_act(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("exec SET sem:v3 ok_from_server_tab; GET sem:v3")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(st.tab, ViewTab::Server6379);
    assert!(st.console_lines.iter().any(|l| l.contains("\"ok_from_server_tab\"")));
    assert_eq!(
        exec(&mut st.server, 1, "GET sem:v3"),
        RespValue::bulk_str("ok_from_server_tab")
    );
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("exec DEL sem:v3")),
        SemanticOutcome::Ok
    );
    assert_eq!(exec(&mut st.server, 1, "GET sem:v3"), RespValue::Null);

    // 3. DB switching & filters
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab keys")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("db 1")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.active_db, 1);
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("db 99")),
        SemanticOutcome::Unsupported
    );
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("db 0")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.active_db, 0);

    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("filter.type zset")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.type_filter, TypeFilter::ZSet);
    assert!(!st.key_rows.is_empty());
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("filter.type all")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("filter.pattern app:*")),
        SemanticOutcome::Ok
    );
    assert!(st.key_rows.iter().all(|r| r.key.starts_with("app:")));
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("clear")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.filter_pattern, "*");

    // 4. Key lifecycle: key.add, key.select, key.expire, key.persist, key.delete
    let before_keys = st.key_rows.len();
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("key.add")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.key_rows.len(), before_keys + 1);
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("key.select app:version")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.selected_key_name(), Some("app:version"));
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("key.expire 120")),
        SemanticOutcome::Ok
    );
    assert!(matches!(
        exec(&mut st.server, 1, "PTTL app:version"),
        RespValue::Integer(ms) if ms > 100_000
    ));
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("key.persist")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        exec(&mut st.server, 1, "PTTL app:version"),
        RespValue::Integer(-1)
    );
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("key.select note:item:1")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("key.delete")),
        SemanticOutcome::Ok
    );
    assert_eq!(exec(&mut st.server, 1, "GET note:item:1"), RespValue::Null);

    // 5. Pub/Sub & Streams via NID_APP_CTL
    let ps_before = st.server.pubsub_log.len();
    assert_eq!(
        handle_semantic_act(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("pubsub.publish agent:events hello-v3")
        ),
        SemanticOutcome::Ok
    );
    assert_eq!(st.server.pubsub_log.len(), ps_before + 1);
    let last_ps = st.server.pubsub_log.back().unwrap();
    assert_eq!(last_ps.channel, "agent:events");
    assert_eq!(last_ps.payload, "hello-v3");
    assert_eq!(last_ps.receivers, 1);

    assert!(st.local_sub_active);
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("pubsub.toggle")),
        SemanticOutcome::Ok
    );
    assert!(!st.local_sub_active);
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("pubsub.toggle")),
        SemanticOutcome::Ok
    );
    assert!(st.local_sub_active);

    let (slen_before, _, _) = st.stream_panel_summary();
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("stream.add")),
        SemanticOutcome::Ok
    );
    let (slen_after, _, _) = st.stream_panel_summary();
    assert_eq!(slen_after, slen_before + 1);
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("stream.read")),
        SemanticOutcome::Ok
    );
    let (_, pel_after_read, _) = st.stream_panel_summary();
    assert!(pel_after_read >= 1);
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("stream.ack")),
        SemanticOutcome::Ok
    );
    let (_, pel_after_ack, _) = st.stream_panel_summary();
    assert_eq!(pel_after_ack, pel_after_read - 1);

    // 6. Server :6379 commands
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("server.start")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.take_effect(), Some(AppEffect::StartServer(6379)));
    st.tcp_running = true;
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("server.toggle")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.take_effect(), Some(AppEffect::StopServer));
    st.tcp_running = false;
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("server.stop")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.take_effect(), Some(AppEffect::StopServer));
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("server.selftest")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.take_effect(), Some(AppEffect::RunTcpSelfTest));

    // 7. Persistence commands
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("persist.save")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.take_effect(), Some(AppEffect::SaveSnapshot));
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("persist.rewrite")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.take_effect(), Some(AppEffect::RewriteAof));
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("persist.flush")),
        SemanticOutcome::Ok
    );
    assert!(st.key_rows.is_empty());
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("persist.reseed")),
        SemanticOutcome::Ok
    );
    assert!(st.key_rows.len() >= 10);

    // 8. Scrolling via SemanticAction::Scroll on ScrollArea AND NID_APP_CTL `scroll`
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab keys")),
        SemanticOutcome::Ok
    );
    for i in 0..10 {
        let cmd = format!("exec SET scroll:k{i:02} v{i}");
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(&cmd)),
            SemanticOutcome::Ok
        );
    }
    assert!(st.key_rows.len() > VISIBLE_KEYS);
    assert_eq!(
        handle_semantic_act(&mut st, NODE_KEYS_SCROLL, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert!(st.key_scroll > 0);
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("scroll bottom")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.key_scroll, st.key_rows.len() - VISIBLE_KEYS);
    assert_eq!(
        handle_semantic_act(&mut st, NODE_KEYS_SCROLL, SemanticAction::Scroll("top")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.key_scroll, 0);

    // Console scrolling
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab console")),
        SemanticOutcome::Ok
    );
    assert!(st.console_lines.len() > VISIBLE_CONSOLE_LINES);
    assert_eq!(
        handle_semantic_act(&mut st, NODE_CON_OUTPUT, SemanticAction::Scroll("top")),
        SemanticOutcome::Ok
    );
    assert_eq!(st.console_scroll, 0);
    assert_eq!(
        handle_semantic_act(&mut st, NODE_CON_OUTPUT, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert!(st.console_scroll > 0);
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("scroll bottom")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        st.console_scroll,
        st.console_lines.len() - VISIBLE_CONSOLE_LINES
    );

    // 9. Presets, help, schema, status
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("preset 0")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("preset 4")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("preset 9")),
        SemanticOutcome::Unsupported
    );
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help")),
        SemanticOutcome::Ok
    );
    assert!(st.status_msg.contains("exec"));
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema")),
        SemanticOutcome::Ok
    );
    assert!(st.status_msg.contains("schema"));
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("status")),
        SemanticOutcome::Ok
    );
    assert!(st.status_msg.contains("tab="));
}

#[test]
fn test_semantic_logger_hooks_bounded_and_auth_redaction() {
    let srv = RedisServer::starter();
    let mut st = KeyFluxState::new(srv, String::from("Boot OK"));

    // 1. Startup lifecycle entry must be recorded immediately
    assert!(
        st.sem_log
            .entries()
            .iter()
            .any(|e| e.kind == LogKind::Lifecycle && e.verb == "app.start"),
        "expected app.start lifecycle entry in sem_log"
    );

    // 2. Human UI clicks record Human actor, FileIo, NetSrv, Cmd entries
    st.handle_hit(Hit::Tab(ViewTab::RespConsole));
    st.handle_hit(Hit::PresetBtn(0));
    st.handle_hit(Hit::BtnSaveSnap);
    let _ = st.take_effect();
    st.handle_hit(Hit::BtnToggleServer);
    let _ = st.take_effect();
    st.handle_hit(Hit::Tab(ViewTab::KeyExplorer));
    st.handle_hit(Hit::DbPill(1));
    st.handle_hit(Hit::DbPill(0));

    assert!(st.sem_log.entries().iter().any(|e| e.actor == LogActor::Human));
    assert!(st.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));
    assert!(st.sem_log.entries().iter().any(|e| e.kind == LogKind::FileIo));
    assert!(st.sem_log.entries().iter().any(|e| e.kind == LogKind::NetSrv));

    // 3. AUTH supersecret & CONFIG SET requirepass supersecret MUST be redacted everywhere!
    assert_eq!(
        handle_semantic_act(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("exec AUTH supersecret")
        ),
        SemanticOutcome::Ok
    );

    // Also test the exact dispatch_action_logged + build_semantic_tree_for_dispatch OS path!
    let arg_cfg = "exec CONFIG SET requirepass supersecret";
    let tree_cfg = build_semantic_tree_for_dispatch(&st, NID_APP_CTL, arg_cfg);
    let mut dispatch_log = app_semantic::SemanticLogger::new("keyflux");
    let out_cfg = dispatch_action_logged(
        NID_APP_CTL,
        101,
        Some(SemanticAction::Command(arg_cfg)),
        &mut dispatch_log,
        st.now_ms(),
        Some(&tree_cfg),
        |nid, act| handle_semantic_act(&mut st, nid, act),
    );
    assert_eq!(out_cfg, SemanticOutcome::Ok);

    let arg_auth = "exec AUTH supersecret";
    let tree_auth = build_semantic_tree_for_dispatch(&st, NID_APP_CTL, arg_auth);
    let out_auth = dispatch_action_logged(
        NID_APP_CTL,
        102,
        Some(SemanticAction::Command(arg_auth)),
        &mut dispatch_log,
        st.now_ms() + 10,
        Some(&tree_auth),
        |nid, act| handle_semantic_act(&mut st, nid, act),
    );
    assert_eq!(out_auth, SemanticOutcome::Ok);

    // Also test console textbox SetValue + tree + Run with AUTH supersecret
    assert_eq!(
        handle_semantic_act(&mut st, NODE_TAB_CONSOLE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(
            &mut st,
            NODE_INPUT_CMD,
            SemanticAction::SetValue("AUTH supersecret")
        ),
        SemanticOutcome::Ok
    );
    let tree_before_run = build_semantic_tree(&st);
    for n in tree_before_run.nodes() {
        assert!(
            !n.value.contains("supersecret") && !n.label.contains("supersecret"),
            "semantic tree leaked password before Run: {:?}",
            n
        );
    }
    assert_eq!(
        handle_semantic_act(&mut st, NODE_BTN_RUN, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );

    // Verify ZERO plaintext secret leaks anywhere in sem_log, dispatch_log, console, wire_log, or tree
    for e in st.sem_log.entries().iter().chain(dispatch_log.entries().iter()) {
        assert!(
            !e.detail.contains("supersecret")
                && !e.target.contains("supersecret")
                && !e.verb.contains("supersecret"),
            "plaintext password leaked in semantic log: {:?}",
            e
        );
    }
    assert!(
        st.sem_log
            .entries()
            .iter()
            .any(|e| e.sensitive && e.detail == "[REDACTED]" && e.target == "AUTH"),
        "expected redacted sensitive AUTH entry in sem_log"
    );
    assert!(
        dispatch_log
            .entries()
            .iter()
            .all(|e| e.sensitive && e.detail == "[REDACTED]"),
        "expected dispatch_log entries for sensitive commands to be redacted"
    );
    for line in &st.console_lines {
        assert!(
            !line.contains("supersecret"),
            "console_lines leaked password: {line}"
        );
    }
    for m in &st.server.wire_log {
        assert!(
            !m.cmd_summary.contains("supersecret"),
            "wire_log leaked password: {}",
            m.cmd_summary
        );
    }
    assert!(!st.cmd_input.contains("supersecret"));

    // 4. Error logging check
    assert_eq!(
        handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("unknown_verb")),
        SemanticOutcome::Unsupported
    );
    assert!(st.sem_log.entries().iter().any(|e| e.kind == LogKind::Error));

    // 5. Standard app_semantic bounded + redaction contract verifier
    assert_logger_bounded_and_redacted(&mut st.sem_log);
}

#[test]
fn test_semantic_schema_json_file_valid_and_in_sync() {
    let raw = include_str!("../semantic.schema.json").trim();
    assert!(
        raw.len() <= SCHEMA_JSON_MAX,
        "semantic.schema.json exceeds 8 KiB: {} bytes",
        raw.len()
    );
    validate_json_strict(raw).expect("semantic.schema.json must be valid JSON");
    assert!(raw.contains("\"app_id\":\"keyflux\""));
    assert!(raw.contains("\"version\":\"1.0.0\""));
    assert!(raw.contains("\"id\":1,\"role\":\"command\",\"label\":\"KeyFlux Control\""));
    for spec in COMMANDS {
        let needle = format!("\"verb\":\"{}\"", spec.verb);
        assert!(
            raw.contains(&needle),
            "semantic.schema.json missing command verb '{}'",
            spec.verb
        );
    }

    let st = KeyFluxState::new(RedisServer::starter(), String::from("Ready"));
    assert_eq!(
        raw,
        schema_json(&st),
        "semantic.schema.json drifted from semantic::schema_json()"
    );
}
