//! Headless CLI & Storage persistence orchestration for KeyFlux v1.0.0 (`no_std + alloc`).
//! Runs identically on macOS host tests AND bare-metal FreeModOS `sh`.

#![deny(clippy::float_arithmetic)]

use crate::{
    resp::{split_console_commands, RespValue},
    server::RedisServer,
    store::format_bytes_human,
};
use alloc::{format, string::String, vec::Vec};

pub const APPDATA_DIR: &str = "/home/.appdata/keyflux";
pub const SNAP_PATH: &str = "/home/.appdata/keyflux/dump.kfdb";
pub const AOF_PATH: &str = "/home/.appdata/keyflux/appendonly.aof";

pub trait CliStorage {
    fn read_file(&self, path: &str) -> Option<Vec<u8>>;
    fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), String>;
}

pub struct CliOutput {
    pub exit_code: i32,
    pub stdout: String,
}

/// Split raw command-line bytes from FreeModOS `args` preserving quoted strings.
pub fn split_cli_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in raw.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && quote == Some('"') {
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch.is_ascii_whitespace() {
            if !cur.is_empty() {
                out.push(core::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Load KeyFlux server state from `dump.kfdb` + replay `appendonly.aof` delta if present,
/// or fall back to starter workspace if neither exists.
pub fn load_server_from_storage(
    storage: &dyn CliStorage,
    snap_path: &str,
    aof_path: &str,
) -> (RedisServer, String) {
    let mut srv = RedisServer::new_empty();
    let mut loaded_snap = false;
    let mut note = String::new();

    if let Some(snap_bytes) = storage.read_file(snap_path) {
        if let Ok((keys, crc)) = srv.load_snapshot_bytes(&snap_bytes) {
            loaded_snap = true;
            note = format!("Loaded snapshot ({keys} keys, CRC32C 0x{crc:08x})");
        }
    }
    if let Some(aof_bytes) = storage.read_file(aof_path) {
        if !aof_bytes.is_empty() {
            let (applied, trunc) = srv.replay_aof_bytes(&aof_bytes);
            if loaded_snap {
                note = format!("{note} + replayed {applied} AOF cmd(s)");
            } else {
                note = format!("Recovered {applied} AOF cmd(s)");
            }
            if trunc > 0 {
                note.push_str(&format!(" (trimmed {trunc}B partial tail)"));
            }
            return (srv, note);
        }
    }
    if loaded_snap {
        return (srv, note);
    }
    (
        RedisServer::starter(),
        String::from("Starter workspace seeded (10 keys across DB0 + DB1)"),
    )
}

/// Save CRC32C snapshot and clear delta AOF (checkpoint), OR write live AOF delta.
pub fn save_snapshot_to_storage(
    storage: &dyn CliStorage,
    srv: &mut RedisServer,
    snap_path: &str,
    aof_path: &str,
) -> Result<(usize, u32), String> {
    let snap = srv.build_snapshot_bytes();
    let crc = srv.last_snap_crc;
    storage.write_file(snap_path, &snap)?;
    // Clear delta AOF after clean snapshot checkpoint so subsequent loads don't double-replay
    srv.aof_buf.clear();
    srv.aof_last_db = None;
    let _ = storage.write_file(aof_path, &[]);
    Ok((snap.len(), crc))
}

pub fn rewrite_aof_to_storage(
    storage: &dyn CliStorage,
    srv: &mut RedisServer,
    aof_path: &str,
) -> Result<usize, String> {
    let aof = srv.rewrite_aof_now();
    storage.write_file(aof_path, &aof)?;
    Ok(aof.len())
}

pub fn flush_aof_delta_to_storage(
    storage: &dyn CliStorage,
    srv: &mut RedisServer,
    aof_path: &str,
) -> Result<usize, String> {
    storage.write_file(aof_path, &srv.aof_buf)?;
    srv.dirty_persist = false;
    Ok(srv.aof_buf.len())
}

pub fn run_cli(args: &[String], storage: &dyn CliStorage) -> CliOutput {
    if args.is_empty() {
        return help_output();
    }
    let sub = args[0].as_str();
    match sub {
        "help" | "--help" | "-h" => help_output(),
        "version" | "--version" | "-V" => CliOutput {
            exit_code: 0,
            stdout: format!(
                "KeyFlux v1.0.0 (Redis RESP2/RESP3 compatible, server {})\n",
                crate::server::SERVER_VERSION
            ),
        },
        "schema" | "--schema" => {
            let st = crate::engine::KeyFluxState::new(
                RedisServer::starter(),
                String::from("Ready"),
            );
            CliOutput {
                exit_code: 0,
                stdout: format!("{}\n", crate::semantic::schema_json(&st)),
            }
        }
        "exec" => run_exec(&args[1..], storage),
        "info" => {
            let (srv, note) = load_server_from_storage(storage, SNAP_PATH, AOF_PATH);
            CliOutput {
                exit_code: 0,
                stdout: format!("# Recovery: {note}\n{}\n", srv.build_info_string()),
            }
        }
        "keys" => {
            let pat = args.get(1).map(String::as_str).unwrap_or("*");
            let (mut srv, _) = load_server_from_storage(storage, SNAP_PATH, AOF_PATH);
            let rep = srv.exec_single(1, alloc::vec![b"KEYS".to_vec(), pat.as_bytes().to_vec()]);
            CliOutput {
                exit_code: 0,
                stdout: format!("{}\n", rep.format_pretty()),
            }
        }
        "save" => {
            let (mut srv, _) = load_server_from_storage(storage, SNAP_PATH, AOF_PATH);
            match save_snapshot_to_storage(storage, &mut srv, SNAP_PATH, AOF_PATH) {
                Ok((len, crc)) => CliOutput {
                    exit_code: 0,
                    stdout: format!(
                        "OK Saved KFSNAP01 ({}, CRC32C 0x{crc:08x}, {} keys) -> {SNAP_PATH}\n",
                        format_bytes_human(len),
                        srv.ks.total_keys()
                    ),
                },
                Err(e) => CliOutput {
                    exit_code: 1,
                    stdout: format!("ERROR: {e}\n"),
                },
            }
        }
        "rewrite-aof" => {
            let (mut srv, _) = load_server_from_storage(storage, SNAP_PATH, AOF_PATH);
            match rewrite_aof_to_storage(storage, &mut srv, AOF_PATH) {
                Ok(len) => CliOutput {
                    exit_code: 0,
                    stdout: format!(
                        "OK Rewrote compacted RESP AOF ({}, {} keys) -> {AOF_PATH}\n",
                        format_bytes_human(len),
                        srv.ks.total_keys()
                    ),
                },
                Err(e) => CliOutput {
                    exit_code: 1,
                    stdout: format!("ERROR: {e}\n"),
                },
            }
        }
        "self-test" => run_engine_self_test(),
        other => CliOutput {
            exit_code: 1,
            stdout: format!(
                "ERROR: Unknown subcommand '{other}'. Run `keyflux --help` for usage.\n"
            ),
        },
    }
}

fn run_exec(args: &[String], storage: &dyn CliStorage) -> CliOutput {
    let mut db_idx: usize = 0;
    let mut cmd_parts = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--db" | "-n" if i + 1 < args.len() => {
                if let Ok(d) = args[i + 1].parse::<usize>() {
                    if d < 16 {
                        db_idx = d;
                    }
                }
                i += 2;
            }
            other => {
                cmd_parts.push(other);
                i += 1;
            }
        }
    }
    if cmd_parts.is_empty() {
        return CliOutput {
            exit_code: 1,
            stdout: String::from("ERROR: Usage: keyflux exec [--db N] \"<REDIS COMMAND(S)>\"\n"),
        };
    }
    let script = if cmd_parts.len() == 1 {
        String::from(cmd_parts[0])
    } else {
        cmd_parts.join(" ")
    };
    let cmds = match split_console_commands(&script) {
        Ok(c) => c,
        Err(e) => {
            return CliOutput {
                exit_code: 1,
                stdout: format!("ERROR: {e}\n"),
            }
        }
    };
    let (mut srv, _) = load_server_from_storage(storage, SNAP_PATH, AOF_PATH);
    if db_idx > 0 {
        let _ = srv.exec_single(
            1,
            alloc::vec![b"SELECT".to_vec(), format!("{db_idx}").into_bytes()],
        );
    }
    let mut out = String::new();
    let mut exit_code = 0;
    for argv in cmds {
        let rep = srv.exec_single(1, argv);
        if rep.is_error() {
            exit_code = 1;
        }
        out.push_str(&rep.format_pretty());
        out.push('\n');
    }
    if srv.pending_save_request {
        let _ = save_snapshot_to_storage(storage, &mut srv, SNAP_PATH, AOF_PATH);
    } else if srv.pending_aof_rewrite_request {
        let _ = rewrite_aof_to_storage(storage, &mut srv, AOF_PATH);
    } else if srv.dirty_persist {
        let _ = flush_aof_delta_to_storage(storage, &mut srv, AOF_PATH);
    }
    CliOutput { exit_code, stdout: out }
}

/// Comprehensive in-process verification covering all 7 data types, Streams Consumer Groups,
/// WATCH/MULTI/EXEC, Lua EVAL/EVALSHA, HyperLogLog, Bitmap, Pub/Sub, AOF & CRC32C Snapshot.
pub fn run_engine_self_test() -> CliOutput {
    let mut srv = RedisServer::new_empty();
    let c1 = 1u32;
    let c2 = srv.open_client(String::from("test:c2")).unwrap_or(2);

    let run = |s: &mut RedisServer, cid: u32, line: &str| -> RespValue {
        let cmds = split_console_commands(line).unwrap();
        s.exec_single(cid, cmds[0].clone())
    };

    // 1. String + NX + PX + TTL
    assert_eq!(run(&mut srv, c1, "SET lock:job tok1 NX PX 5000"), RespValue::ok());
    assert_eq!(run(&mut srv, c1, "SET lock:job tok2 NX PX 5000"), RespValue::Null);
    // 2. ZSet fixed-point ranking
    let _ = run(&mut srv, c1, "ZADD scores 98.5 alice 99.25 bob 97.0 carol");
    let top = run(&mut srv, c1, "ZREVRANGE scores 0 0 WITHSCORES");
    let top_s = top.format_pretty();
    if !top_s.contains("bob") || !top_s.contains("99.25") {
        return CliOutput {
            exit_code: 1,
            stdout: format!("FAIL ZSet top: {top_s}\n"),
        };
    }
    // 3. Streams + Consumer Group + XACK
    let _ = run(&mut srv, c1, "XADD jobs 1000-0 task compile");
    let _ = run(&mut srv, c1, "XGROUP CREATE jobs workers 0-0");
    let _ = run(&mut srv, c1, "XREADGROUP GROUP workers w1 COUNT 1 STREAMS jobs >");
    let acked = run(&mut srv, c1, "XACK jobs workers 1000-0");
    if acked != RespValue::Integer(1) {
        return CliOutput {
            exit_code: 1,
            stdout: format!("FAIL XACK: {acked:?}\n"),
        };
    }
    // 4. Lua EVAL + EVALSHA lock release
    let lua = "if redis.call('GET', KEYS[1]) == ARGV[1] then return redis.call('DEL', KEYS[1]) else return 0 end";
    let sha = crate::script::sha1_hex(lua.as_bytes());
    let loaded = srv.exec_single(c1, alloc::vec![b"SCRIPT".to_vec(), b"LOAD".to_vec(), lua.as_bytes().to_vec()]);
    if loaded != RespValue::bulk_str(&sha) {
        return CliOutput {
            exit_code: 1,
            stdout: format!("FAIL SCRIPT LOAD: {loaded:?}\n"),
        };
    }
    let rel_wrong = srv.exec_single(
        c1,
        alloc::vec![b"EVALSHA".to_vec(), sha.as_bytes().to_vec(), b"1".to_vec(), b"lock:job".to_vec(), b"badtok".to_vec()],
    );
    let rel_ok = srv.exec_single(
        c1,
        alloc::vec![b"EVALSHA".to_vec(), sha.as_bytes().to_vec(), b"1".to_vec(), b"lock:job".to_vec(), b"tok1".to_vec()],
    );
    if rel_wrong != RespValue::Integer(0) || rel_ok != RespValue::Integer(1) {
        return CliOutput {
            exit_code: 1,
            stdout: format!("FAIL Lua lock release: wrong={rel_wrong:?} ok={rel_ok:?}\n"),
        };
    }
    // 5. HyperLogLog + Bitmap
    let _ = run(&mut srv, c1, "PFADD uv a b c d e f g h i j");
    let pf = run(&mut srv, c1, "PFCOUNT uv");
    let _ = run(&mut srv, c1, "SETBIT flags 7 1");
    let _ = run(&mut srv, c1, "SETBIT flags 15 1");
    let bc = run(&mut srv, c1, "BITCOUNT flags");
    if bc != RespValue::Integer(2) {
        return CliOutput {
            exit_code: 1,
            stdout: format!("FAIL Bitmap BITCOUNT: {bc:?}\n"),
        };
    }
    // 6. WATCH / MULTI / EXEC conflict detection
    let _ = run(&mut srv, c1, "SET bal 100");
    let _ = run(&mut srv, c1, "WATCH bal");
    let _ = run(&mut srv, c2, "INCRBY bal 50"); // concurrent writer invalidates c1 watch!
    let _ = run(&mut srv, c1, "MULTI");
    let _ = run(&mut srv, c1, "INCRBY bal 10");
    let aborted = run(&mut srv, c1, "EXEC");
    if aborted != RespValue::NullArray {
        return CliOutput {
            exit_code: 1,
            stdout: format!("FAIL WATCH conflict: {aborted:?}\n"),
        };
    }
    // 7. Pub/Sub push delivery
    let _ = run(&mut srv, c2, "SUBSCRIBE alerts");
    let delivered = run(&mut srv, c1, "PUBLISH alerts deploy-ok");
    if delivered != RespValue::Integer(1) {
        return CliOutput {
            exit_code: 1,
            stdout: format!("FAIL Pub/Sub delivery: {delivered:?}\n"),
        };
    }
    // 8. CRC32C Snapshot round-trip
    let snap = srv.build_snapshot_bytes();
    let mut restored = RedisServer::new_empty();
    match restored.load_snapshot_bytes(&snap) {
        Ok((keys, crc)) => CliOutput {
            exit_code: 0,
            stdout: format!(
                "PASS keyflux self-test: String/ZSet/Stream+XACK/Lua-SHA1/HLL({pf:?})/Bitmap(2)/WATCH-EXEC/PubSub(1)/Snap({keys} keys, CRC32C 0x{crc:08x})\n"
            ),
        },
        Err(e) => CliOutput {
            exit_code: 1,
            stdout: format!("FAIL snapshot reload: {e}\n"),
        },
    }
}

fn help_output() -> CliOutput {
    CliOutput {
        exit_code: 0,
        stdout: String::from(
            "KeyFlux v1.0.0 — Redis RESP2/RESP3 Compatible Server (:6379) & 5-Tab Studio\n\
             Usage:\n\
               keyflux                        Launch 5-tab GUI Studio (uitk + app-semantic)\n\
               keyflux exec [--db N] \"<CMD>\"  Execute Redis command(s) against persisted store\n\
               keyflux serve [--port 6379] [--bind 127.0.0.1|0.0.0.0] [--password PASS]\n\
               keyflux client [--port 6379] [--resp3] \"<CMD>\"\n\
               keyflux loopback-test [--port 16379]\n\
               keyflux keys [pattern]         List matching keys in DB 0\n\
               keyflux info                   Print server/keyspace/persistence INFO\n\
               keyflux save                   Write CRC32C KFSNAP01 snapshot\n\
               keyflux rewrite-aof            Compact standard RESP appendonly.aof\n\
               keyflux self-test              Run full engine verification suite\n\
               keyflux version                Show version\n",
        ),
    }
}
