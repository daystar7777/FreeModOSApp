//! Comprehensive host unit & integration tests for KeyFlux v1.0.0.

use keyflux::{
    cli::{load_server_from_storage, run_cli, save_snapshot_to_storage, CliStorage, AOF_PATH, SNAP_PATH},
    engine::KeyFluxState,
    layout::ViewTab,
    persist::{decode_snapshot, encode_snapshot, generate_aof_rewrite},
    resp::{encode_command_vecs, pop_resp_value, split_console_commands, RespValue},
    script::sha1_hex,
    semantic::{
        build_semantic_tree, handle_semantic_act, NODE_BTN_ADD_KEY, NODE_BTN_PS_PUBLISH,
        NODE_BTN_RUN, NODE_BTN_STRM_ACK, NODE_BTN_STRM_ADD, NODE_BTN_STRM_READ, NODE_INPUT_CMD,
        NODE_PRESET_BASE, NODE_TAB_CONSOLE, NODE_TAB_KEYS, NODE_TAB_PERSIST, NODE_TAB_PUBSUB,
        NODE_TAB_SERVER,
    },
    server::RedisServer,
};
use app_semantic::{SemanticAction, SemanticOutcome};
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
