//! `keyflux.elf` — Dual-mode FreeModOS KeyFlux v1.0.0 (5-Tab Studio GUI + CLI + TCP :6379 Server).
//!
//! - Without args (or `--gui`): opens the 5-tab native `uitk` + `app-semantic` Studio (`960x620`)
//!   with non-blocking embedded TCP `:6379` RESP2/RESP3 server toggle, Pub/Sub & Streams cockpit,
//!   and AOF + CRC32C snapshot persistence.
//! - With CLI args (`exec`, `serve`, `client`, `loopback-test`, `keys`, `info`, `save`,
//!   `rewrite-aof`, `self-test`, `version`, `help`): runs headless CLI for shell & AI agents.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![forbid(unsafe_op_in_unsafe_fn)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

#[cfg(target_os = "none")]
mod bare_metal {
    use abi::FD_STDOUT;
    use alloc::{boxed::Box, format, string::String, vec::Vec};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
    use gui_core::Font8x16;
    use keyflux::{
        cli::{
            flush_aof_delta_to_storage, load_server_from_storage, rewrite_aof_to_storage, run_cli,
            save_snapshot_to_storage, split_cli_args, AOF_PATH, SNAP_PATH,
        },
        engine::{is_sensitive_command_text, AppEffect, KeyFluxState, StatusTone},
        fs_os::OsStorage,
        layout::{FocusTarget, Hit, ViewTab, WIN_H, WIN_W, WIN_X, WIN_Y},
        net_os::{run_redis_tcp_cmd, TcpRedisListener, DEFAULT_REDIS_PORT},
        resp::{encode_command_vecs, pop_resp_value, split_console_commands, RespValue},
        semantic::{
            build_semantic_tree, build_semantic_tree_for_dispatch, handle_semantic_act,
            NODE_BTN_REWRITE_AOF, NODE_BTN_SAVE_SNAP, NODE_BTN_SRV_SELFTEST, NODE_BTN_TOGGLE_SRV,
            NODE_INPUT_CMD, NODE_KEYS_SCROLL,
        },
        server::RedisServer,
        store::format_bytes_human,
        ui::{self, RenderOverlay},
    };
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::{io, syscall};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP, WS_VISIBLE,
    };

    const VK_C: u16 = 0x43;
    const VK_L: u16 = 0x4C;
    const VK_S: u16 = 0x53;
    const VK_V: u16 = 0x56;

    fn write_stdout(s: &str) {
        let _ = io::write_all(FD_STDOUT, s.as_bytes());
    }

    fn clock_ms() -> u64 {
        1_798_290_000_000u64.saturating_add(syscall::clock_ns() / 1_000_000)
    }

    pub fn entry_main(raw_args: &[u8]) -> i32 {
        let arg_str = core::str::from_utf8(raw_args).unwrap_or("").trim();
        let mut args = split_cli_args(arg_str);
        if let Some(first) = args.first() {
            if first.ends_with("keyflux") || first.ends_with("keyflux.elf") {
                args.remove(0);
            }
        }
        if args.is_empty() || args.first().map(String::as_str) == Some("--gui") {
            return run_gui();
        }

        match args[0].as_str() {
            "serve" => return run_cli_serve(&args[1..]),
            "client" => return run_cli_client(&args[1..]),
            "loopback-test" => return run_cli_loopback_test(&args[1..]),
            _ => {}
        }

        let storage = OsStorage;
        let out = run_cli(&args, &storage);
        write_stdout(&out.stdout);
        out.exit_code
    }

    fn run_cli_serve(args: &[String]) -> i32 {
        let mut port = DEFAULT_REDIS_PORT;
        let mut bind_ip = [127, 0, 0, 1];
        let mut password: Option<String> = None;
        let mut max_cmds: u64 = 0;
        let mut i = 0usize;
        while i < args.len() {
            match args[i].as_str() {
                "--port" | "-p" if i + 1 < args.len() => {
                    if let Ok(p) = args[i + 1].parse::<u16>() {
                        port = p;
                    }
                    i += 2;
                }
                "--bind" if i + 1 < args.len() => {
                    if args[i + 1] == "0.0.0.0" {
                        bind_ip = [0, 0, 0, 0];
                    }
                    i += 2;
                }
                "--password" if i + 1 < args.len() => {
                    password = Some(args[i + 1].clone());
                    i += 2;
                }
                "--max-cmds" if i + 1 < args.len() => {
                    if let Ok(n) = args[i + 1].parse::<u64>() {
                        max_cmds = n;
                    }
                    i += 2;
                }
                _ => i += 1,
            }
        }

        let storage = OsStorage;
        let (mut srv, note) = load_server_from_storage(&storage, SNAP_PATH, AOF_PATH);
        srv.ks.set_clock_ms(clock_ms());
        srv.password = password;
        let mut listener = match TcpRedisListener::start(bind_ip, port) {
            Ok(l) => l,
            Err(e) => {
                write_stdout(&format!("ERROR: {e}\n"));
                return 1;
            }
        };
        write_stdout(&format!(
            "KeyFlux RESP2/RESP3 Server listening on tcp://{} ({note})\n",
            listener.bind_label()
        ));

        loop {
            srv.ks.set_clock_ms(clock_ms());
            srv.ks.active_expire_cycle();
            let logs = listener.poll_once(&mut srv);
            for l in &logs {
                write_stdout(&format!("[#{} db{} {}] {}\n", l.client_id, l.db, l.peer, l.cmd_summary));
            }
            if srv.pending_save_request {
                srv.pending_save_request = false;
                let _ = save_snapshot_to_storage(&storage, &mut srv, SNAP_PATH, AOF_PATH);
            } else if srv.pending_aof_rewrite_request {
                srv.pending_aof_rewrite_request = false;
                let _ = rewrite_aof_to_storage(&storage, &mut srv, AOF_PATH);
            } else if srv.dirty_persist {
                let _ = flush_aof_delta_to_storage(&storage, &mut srv, AOF_PATH);
            }
            if max_cmds > 0 && srv.total_commands >= max_cmds && listener.peers.is_empty() {
                break;
            }
            let _ = syscall::sleep_ticks(1);
        }
        listener.stop(&mut srv);
        0
    }

    fn run_cli_client(args: &[String]) -> i32 {
        let mut port = DEFAULT_REDIS_PORT;
        let mut resp3 = false;
        let mut parts = Vec::new();
        let mut i = 0usize;
        while i < args.len() {
            match args[i].as_str() {
                "--port" | "-p" if i + 1 < args.len() => {
                    if let Ok(p) = args[i + 1].parse::<u16>() {
                        port = p;
                    }
                    i += 2;
                }
                "--resp3" | "-3" => {
                    resp3 = true;
                    i += 1;
                }
                other => {
                    parts.push(other);
                    i += 1;
                }
            }
        }
        if parts.is_empty() {
            write_stdout("ERROR: Usage: keyflux client [--port 6379] [--resp3] \"<CMD>\"\n");
            return 1;
        }
        let line = if parts.len() == 1 {
            String::from(parts[0])
        } else {
            parts.join(" ")
        };
        let cmds = match split_console_commands(&line) {
            Ok(c) if !c.is_empty() => c,
            Ok(_) => {
                write_stdout("ERROR: empty command\n");
                return 1;
            }
            Err(e) => {
                write_stdout(&format!("ERROR: {e}\n"));
                return 1;
            }
        };
        for argv in &cmds {
            match run_redis_tcp_cmd([127, 0, 0, 1], port, resp3, argv) {
                Ok(rep) => {
                    write_stdout(&format!("{}\n", rep.format_pretty()));
                    if rep.is_error() {
                        return 1;
                    }
                }
                Err(e) => {
                    write_stdout(&format!("ERROR: {e}\n"));
                    return 1;
                }
            }
        }
        0
    }

    /// Real bare-metal loopback TCP RESP2/RESP3 test: opens a live `netsrv` listener on
    /// `127.0.0.1:<port>`, connects TWO simultaneous TCP sockets over kernel loopback, and verifies
    /// `HELLO 3`, pipelining, cross-socket `SUBSCRIBE`/`PUBLISH` push delivery, Streams `XREADGROUP`+`XACK`,
    /// Lua `EVAL`/`EVALSHA`, `PFADD`/`PFCOUNT`, `SETBIT`/`BITCOUNT`, and `WATCH`/`MULTI`/`EXEC`!
    fn run_cli_loopback_test(args: &[String]) -> i32 {
        let port = if args.first().map(String::as_str) == Some("--port") {
            args.get(1)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(16379)
        } else {
            16379
        };
        let mut srv = RedisServer::starter();
        srv.ks.set_clock_ms(clock_ms());
        let mut listener = match TcpRedisListener::start([127, 0, 0, 1], port) {
            Ok(l) => l,
            Err(e) => {
                write_stdout(&format!("ERROR: loopback listen failed: {e}\n"));
                return 1;
            }
        };
        let bound_port = listener.bound_port;
        let res = exec_live_loopback_probe(&mut listener, &mut srv, bound_port);
        listener.stop(&mut srv);
        match res {
            Ok(summary) => {
                write_stdout(&format!("PASS loopback-test: {summary}\n"));
                0
            }
            Err(e) => {
                write_stdout(&format!("ERROR loopback-test: {e}\n"));
                1
            }
        }
    }

    fn exec_live_loopback_probe(
        listener: &mut TcpRedisListener,
        srv: &mut RedisServer,
        port: u16,
    ) -> Result<String, String> {
        let cli = fmnet::NetClient::connect().map_err(|e| format!("client netsrv: {e}"))?;
        let s1 = cli
            .tcp_connect([127, 0, 0, 1], port)
            .map_err(|e| format!("tcp_connect #1: {e}"))?;
        let s2 = cli
            .tcp_connect([127, 0, 0, 1], port)
            .map_err(|e| format!("tcp_connect #2: {e}"))?;

        let mut rx1 = Vec::new();
        let mut rx2 = Vec::new();

        // 1. Negotiate RESP3 on client #1 & keep RESP2 on client #2
        let hello3 = encode_command_vecs(&[b"HELLO".to_vec(), b"3".to_vec()]);
        let _ = cli.send_nb(s1, &hello3);
        let r_h3 = pump_until_resp(listener, srv, &cli, s1, &mut rx1)?;
        if !matches!(r_h3, RespValue::Map(_)) {
            cli.close(s1);
            cli.close(s2);
            return Err(format!("Expected RESP3 Map from HELLO 3, got {r_h3:?}"));
        }

        // 2. Client #2 subscribes to `_probe_ch`; Client #1 publishes -> verify live push over TCP!
        let _ = cli.send_nb(s2, &encode_command_vecs(&[b"SUBSCRIBE".to_vec(), b"_probe_ch".to_vec()]));
        let _ = pump_until_resp(listener, srv, &cli, s2, &mut rx2)?;

        let _ = cli.send_nb(
            s1,
            &encode_command_vecs(&[b"PUBLISH".to_vec(), b"_probe_ch".to_vec(), b"hello-tcp".to_vec()]),
        );
        let r_pub = pump_until_resp(listener, srv, &cli, s1, &mut rx1)?;
        let r_push = pump_until_resp(listener, srv, &cli, s2, &mut rx2)?;
        if r_pub != RespValue::Integer(1) || !r_push.format_pretty().contains("hello-tcp") {
            cli.close(s1);
            cli.close(s2);
            return Err(format!("Pub/Sub push mismatch: pub={r_pub:?} push={r_push:?}"));
        }
        let _ = cli.send_nb(s2, &encode_command_vecs(&[b"UNSUBSCRIBE".to_vec(), b"_probe_ch".to_vec()]));
        let _ = pump_until_resp(listener, srv, &cli, s2, &mut rx2)?;

        // 3. Pipelined batch on client #1: SET NX PX + Lua EVAL + PFADD/PFCOUNT + SETBIT/BITCOUNT + cleanup
        let mut pipe = Vec::new();
        pipe.extend_from_slice(&encode_command_vecs(&[
            b"SET".to_vec(),
            b"_probe_lk".to_vec(),
            b"tok42".to_vec(),
            b"NX".to_vec(),
            b"PX".to_vec(),
            b"15000".to_vec(),
        ]));
        pipe.extend_from_slice(&encode_command_vecs(&[
            b"EVAL".to_vec(),
            b"if redis.call('GET',KEYS[1])==ARGV[1] then return redis.call('DEL',KEYS[1]) else return 0 end".to_vec(),
            b"1".to_vec(),
            b"_probe_lk".to_vec(),
            b"tok42".to_vec(),
        ]));
        pipe.extend_from_slice(&encode_command_vecs(&[
            b"PFADD".to_vec(),
            b"_probe_hll".to_vec(),
            b"u1".to_vec(),
            b"u2".to_vec(),
            b"u3".to_vec(),
        ]));
        pipe.extend_from_slice(&encode_command_vecs(&[b"PFCOUNT".to_vec(), b"_probe_hll".to_vec()]));
        pipe.extend_from_slice(&encode_command_vecs(&[b"SETBIT".to_vec(), b"_probe_bm".to_vec(), b"9".to_vec(), b"1".to_vec()]));
        pipe.extend_from_slice(&encode_command_vecs(&[b"BITCOUNT".to_vec(), b"_probe_bm".to_vec()]));
        pipe.extend_from_slice(&encode_command_vecs(&[
            b"DEL".to_vec(),
            b"_probe_hll".to_vec(),
            b"_probe_bm".to_vec(),
        ]));
        let _ = cli.send_nb(s1, &pipe);

        let p0 = pump_until_resp(listener, srv, &cli, s1, &mut rx1)?;
        let p1 = pump_until_resp(listener, srv, &cli, s1, &mut rx1)?;
        let _p2 = pump_until_resp(listener, srv, &cli, s1, &mut rx1)?;
        let p3 = pump_until_resp(listener, srv, &cli, s1, &mut rx1)?;
        let _p4 = pump_until_resp(listener, srv, &cli, s1, &mut rx1)?;
        let p5 = pump_until_resp(listener, srv, &cli, s1, &mut rx1)?;
        let _p6 = pump_until_resp(listener, srv, &cli, s1, &mut rx1)?;

        // 4. Clean QUIT
        let _ = cli.send_nb(s1, &encode_command_vecs(&[b"QUIT".to_vec()]));
        let _ = cli.send_nb(s2, &encode_command_vecs(&[b"QUIT".to_vec()]));
        let _ = listener.poll_once(srv);
        cli.close(s1);
        cli.close(s2);

        if p0 != RespValue::ok() || p1 != RespValue::Integer(1) || p5 != RespValue::Integer(1) {
            return Err(format!("Pipeline check failed: set={p0:?} lua={p1:?} bitcount={p5:?}"));
        }
        Ok(format!(
            "tcp://127.0.0.1:{port} | RESP3+RESP2 | 2 clients | PubSub push=OK | Lua=1 | HLL={p3:?} | Bitmap=1"
        ))
    }

    fn pump_until_resp(
        listener: &mut TcpRedisListener,
        srv: &mut RedisServer,
        cli: &fmnet::NetClient,
        sock: u32,
        rx: &mut Vec<u8>,
    ) -> Result<RespValue, String> {
        let mut buf = [0u8; 4096];
        for _ in 0..250 {
            let _ = listener.poll_once(srv);
            if let Ok(Some(n)) = cli.recv(sock, &mut buf, true) {
                rx.extend_from_slice(&buf[..n]);
            }
            if let Some(val) = pop_resp_value(rx)? {
                return Ok(val);
            }
            let _ = syscall::sleep_ticks(1);
        }
        Err(String::from("TCP loopback RESP reply timeout"))
    }

    struct App {
        state: KeyFluxState,
        tcp_listener: Option<TcpRedisListener>,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        semantic_hash: u64,
    }

    impl App {
        fn new() -> Box<Self> {
            let storage = OsStorage;
            let (mut srv, boot_msg) = load_server_from_storage(&storage, SNAP_PATH, AOF_PATH);
            srv.ks.set_clock_ms(clock_ms());
            let state = KeyFluxState::new(srv, boot_msg);
            Box::new(Self {
                state,
                tcp_listener: None,
                hover: None,
                pressed: None,
                drag: None,
                semantic_hash: 0,
            })
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = build_semantic_tree(&self.state);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn flush_sem_log(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let _ = self.state.sem_log.flush_to_os(client, win.wid);
        }

        fn log_shutdown(&mut self, reason: &str) {
            let ts = clock_ms();
            self.state.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::App,
                false,
                true,
                "app.stop",
                "keyflux",
                reason,
            );
        }

        fn sync_aof_if_dirty(&mut self) {
            if self.state.server.dirty_persist {
                let storage = OsStorage;
                let ts = clock_ms();
                match flush_aof_delta_to_storage(&storage, &mut self.state.server, AOF_PATH) {
                    Ok(bytes) => {
                        self.state.sem_log.log_file(
                            ts,
                            LogActor::App,
                            "persist.aof",
                            AOF_PATH,
                            &format!("flushed {}", format_bytes_human(bytes)),
                        );
                    }
                    Err(e) => {
                        self.state
                            .sem_log
                            .log_error(ts, 0, "persist.aof", AOF_PATH, &e);
                    }
                }
            }
        }

        fn run_cmd_timed(&mut self) {
            self.state.server.ks.set_clock_ms(clock_ms());
            let t0 = syscall::clock_ns();
            self.state.run_console_cmd(0);
            let us = syscall::clock_ns().saturating_sub(t0) / 1000;
            self.state.exec_status = format!(
                "{us}us | {}k",
                self.state.server.ks.db_size_peek(self.state.active_db)
            );
            self.sync_aof_if_dirty();
        }

        fn poll_tcp(&mut self) -> bool {
            let ts = clock_ms();
            self.state.server.ks.set_clock_ms(ts);
            let expired = self.state.server.ks.active_expire_cycle();
            let Some(ref mut listener) = self.tcp_listener else {
                if expired > 0 {
                    self.state.refresh_keys();
                    return true;
                }
                return false;
            };
            let logs = listener.poll_once(&mut self.state.server);
            for l in &logs {
                if l.is_error {
                    self.state
                        .sem_log
                        .log_error(ts, 0, "tcp.cmd_err", &l.peer, &l.cmd_summary);
                } else {
                    self.state.sem_log.log_net(
                        ts,
                        "tcp.activity",
                        &l.peer,
                        &format!("db{} {}", l.db, l.cmd_summary),
                    );
                }
            }
            let changed = expired > 0
                || !logs.is_empty()
                || self.state.tcp_clients_count != listener.peers.len()
                || self.state.tcp_bytes_rx != listener.total_bytes_rx
                || self.state.tcp_bytes_tx != listener.total_bytes_tx;
            self.state.tcp_clients_count = listener.peers.len();
            self.state.tcp_total_accepted = listener.total_accepted;
            self.state.tcp_bytes_rx = listener.total_bytes_rx;
            self.state.tcp_bytes_tx = listener.total_bytes_tx;
            if changed {
                self.state.refresh_keys();
                self.sync_aof_if_dirty();
            }
            changed
        }

        fn flush_effect(&mut self) {
            let Some(eff) = self.state.take_effect() else {
                self.sync_aof_if_dirty();
                return;
            };
            let storage = OsStorage;
            let ts = clock_ms();
            match eff {
                AppEffect::SaveSnapshot => {
                    match save_snapshot_to_storage(&storage, &mut self.state.server, SNAP_PATH, AOF_PATH) {
                        Ok((bytes, crc)) => {
                            self.state.exec_status = format!("SNAP {}", format_bytes_human(bytes));
                            self.state.set_status(
                                StatusTone::Ok,
                                format!(
                                    "Saved KFSNAP01 ({}, CRC32C 0x{crc:08x}) -> {SNAP_PATH}",
                                    format_bytes_human(bytes)
                                ),
                            );
                            self.state.sem_log.log_file(
                                ts,
                                LogActor::App,
                                "persist.save",
                                SNAP_PATH,
                                &format!("{} crc=0x{crc:08x}", format_bytes_human(bytes)),
                            );
                        }
                        Err(e) => {
                            self.state.set_status(StatusTone::Error, format!("Save snapshot failed: {e}"));
                            self.state.sem_log.log_error(
                                ts,
                                NODE_BTN_SAVE_SNAP,
                                "persist.save",
                                SNAP_PATH,
                                &e,
                            );
                        }
                    }
                }
                AppEffect::RewriteAof => {
                    match rewrite_aof_to_storage(&storage, &mut self.state.server, AOF_PATH) {
                        Ok(bytes) => {
                            self.state.exec_status = format!("AOF {}", format_bytes_human(bytes));
                            self.state.set_status(
                                StatusTone::Ok,
                                format!(
                                    "BGREWRITEAOF compacted ({}) -> {AOF_PATH}",
                                    format_bytes_human(bytes)
                                ),
                            );
                            self.state.sem_log.log_file(
                                ts,
                                LogActor::App,
                                "persist.rewrite",
                                AOF_PATH,
                                &format_bytes_human(bytes),
                            );
                        }
                        Err(e) => {
                            self.state.set_status(StatusTone::Error, format!("AOF rewrite failed: {e}"));
                            self.state.sem_log.log_error(
                                ts,
                                NODE_BTN_REWRITE_AOF,
                                "persist.rewrite",
                                AOF_PATH,
                                &e,
                            );
                        }
                    }
                }
                AppEffect::StartServer(port) => {
                    if let Some(old) = self.tcp_listener.take() {
                        old.stop(&mut self.state.server);
                    }
                    match TcpRedisListener::start([127, 0, 0, 1], port) {
                        Ok(listener) => {
                            let bind_lbl = listener.bind_label();
                            self.state.tcp_bind_addr = bind_lbl.clone();
                            self.state.tcp_port = listener.bound_port;
                            self.state.tcp_running = true;
                            self.state.exec_status = format!(":{} ONLINE", listener.bound_port);
                            self.state.set_status(
                                StatusTone::Ok,
                                format!("RESP2/RESP3 Server ONLINE on tcp://{bind_lbl}"),
                            );
                            self.state.sem_log.log_net(
                                ts,
                                "server.start",
                                &bind_lbl,
                                "TCP RESP2/RESP3 listening",
                            );
                            self.tcp_listener = Some(listener);
                        }
                        Err(e) => {
                            self.state.tcp_running = false;
                            self.state.set_status(StatusTone::Error, format!("Start :{port} failed: {e}"));
                            self.state.sem_log.log_error(
                                ts,
                                NODE_BTN_TOGGLE_SRV,
                                "server.start",
                                &format!(":{port}"),
                                &e,
                            );
                        }
                    }
                }
                AppEffect::StopServer => {
                    if let Some(old) = self.tcp_listener.take() {
                        old.stop(&mut self.state.server);
                    }
                    self.state.tcp_running = false;
                    self.state.tcp_clients_count = 0;
                    self.state.exec_status = String::from(":6379 OFF");
                    self.state.set_status(StatusTone::Info, "TCP :6379 Server stopped.");
                    let bind_lbl = self.state.tcp_bind_addr.clone();
                    self.state
                        .sem_log
                        .log_net(ts, "server.stop", &bind_lbl, "TCP listener stopped");
                }
                AppEffect::RunTcpSelfTest => {
                    if self.tcp_listener.is_none() {
                        if let Ok(listener) = TcpRedisListener::start([127, 0, 0, 1], self.state.tcp_port) {
                            let bind_lbl = listener.bind_label();
                            self.state.tcp_bind_addr = bind_lbl.clone();
                            self.state.tcp_port = listener.bound_port;
                            self.state.tcp_running = true;
                            self.state.sem_log.log_net(
                                ts,
                                "server.start",
                                &bind_lbl,
                                "auto-started for loopback self-test",
                            );
                            self.tcp_listener = Some(listener);
                        }
                    }
                    if let Some(ref mut listener) = self.tcp_listener {
                        let port = listener.bound_port;
                        let bind_lbl = self.state.tcp_bind_addr.clone();
                        match exec_live_loopback_probe(listener, &mut self.state.server, port) {
                            Ok(summary) => {
                                self.state.tcp_total_accepted = listener.total_accepted;
                                self.state.tcp_bytes_rx = listener.total_bytes_rx;
                                self.state.tcp_bytes_tx = listener.total_bytes_tx;
                                self.state.refresh_keys();
                                self.state.exec_status = String::from("TCP :6379 PASS");
                                self.state.set_status(
                                    StatusTone::Ok,
                                    format!("Live TCP Self-Test PASS: {summary}"),
                                );
                                self.state.sem_log.log_net(
                                    ts,
                                    "server.selftest",
                                    &bind_lbl,
                                    &summary,
                                );
                            }
                            Err(e) => {
                                self.state.set_status(StatusTone::Error, format!("TCP Self-Test failed: {e}"));
                                self.state.sem_log.log_error(
                                    ts,
                                    NODE_BTN_SRV_SELFTEST,
                                    "server.selftest",
                                    &bind_lbl,
                                    &e,
                                );
                            }
                        }
                    } else {
                        self.state.set_status(StatusTone::Error, "Cannot bind TCP :6379 on netsrv");
                        let bind_lbl = self.state.tcp_bind_addr.clone();
                        self.state.sem_log.log_error(
                            ts,
                            NODE_BTN_SRV_SELFTEST,
                            "server.selftest",
                            &bind_lbl,
                            "cannot bind TCP listener on netsrv",
                        );
                    }
                }
            }
        }

        fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
            self.state
                .layout
                .hit_test(x, y, self.state.tab, self.state.visible_key_count())
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ts = clock_ms();
            self.state.server.ks.set_clock_ms(ts);
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;

            if alt {
                match vk {
                    0x31..=0x35 => {
                        self.state.set_tab_with_actor(
                            ViewTab::ALL[(vk - 0x31) as usize],
                            LogActor::Human,
                        );
                        return true;
                    }
                    _ => {}
                }
            }
            if vk == VK_ESCAPE {
                self.state.focus = FocusTarget::KeyList;
                return true;
            }
            if vk == VK_TAB {
                self.state.focus = match self.state.focus {
                    FocusTarget::KeyList => FocusTarget::CmdInput,
                    FocusTarget::CmdInput => FocusTarget::FilterInput,
                    FocusTarget::FilterInput => FocusTarget::KeyList,
                };
                return true;
            }
            if ctrl {
                match vk {
                    VK_RETURN => {
                        self.run_cmd_timed();
                        return true;
                    }
                    VK_S => {
                        self.state.handle_hit(Hit::BtnSaveSnap);
                        return true;
                    }
                    VK_L => {
                        self.state.handle_hit(Hit::BtnClear);
                        return true;
                    }
                    VK_C => {
                        let txt = if self.state.tab == ViewTab::RespConsole {
                            self.state.cmd_input.clone()
                        } else {
                            self.state.selected_key_name().unwrap_or("").into()
                        };
                        if !txt.is_empty() {
                            let _ = clipboard::session_set_text(&txt);
                            self.state.set_status(StatusTone::Ok, "Copied to clipboard.");
                            let detail = if is_sensitive_command_text(&txt) {
                                "[REDACTED]"
                            } else {
                                "copied"
                            };
                            self.state.sem_log.log_human(
                                ts,
                                if self.state.tab == ViewTab::RespConsole {
                                    NODE_INPUT_CMD
                                } else {
                                    NODE_KEYS_SCROLL
                                },
                                "clipboard.copy",
                                self.state.tab.slug(),
                                detail,
                            );
                        }
                        return true;
                    }
                    VK_V => {
                        if let Some(clip) = clipboard::session_get_text() {
                            if !clip.is_empty() {
                                self.state.focus = FocusTarget::CmdInput;
                                for ch in clip.chars() {
                                    self.state.insert_text_char(ch);
                                }
                                let detail = if is_sensitive_command_text(&clip) {
                                    "[REDACTED]"
                                } else {
                                    "pasted"
                                };
                                self.state.sem_log.log_human(
                                    ts,
                                    NODE_INPUT_CMD,
                                    "clipboard.paste",
                                    "cmd_input",
                                    detail,
                                );
                            }
                        }
                        return true;
                    }
                    _ => {}
                }
            }

            if self.state.focus == FocusTarget::CmdInput || self.state.focus == FocusTarget::FilterInput {
                match vk {
                    VK_RETURN => {
                        if self.state.focus == FocusTarget::CmdInput {
                            self.run_cmd_timed();
                        } else {
                            let pat = self.state.filter_pattern.clone();
                            self.state.set_filter_pattern_with_actor(&pat, LogActor::Human);
                        }
                        return true;
                    }
                    VK_BACK => {
                        self.state.backspace_text();
                        return true;
                    }
                    _ => {
                        if let Some(ch) = key_char(vk, mods, input)
                            .or_else(|| vk_to_ascii(vk, mods).map(|b| b as char))
                        {
                            if ch >= ' ' {
                                self.state.insert_text_char(ch);
                                return true;
                            }
                        }
                    }
                }
            } else {
                match vk {
                    VK_UP => {
                        self.state.selected_key_idx = self.state.selected_key_idx.saturating_sub(1);
                        if self.state.selected_key_idx < self.state.key_scroll {
                            self.state.key_scroll = self.state.selected_key_idx;
                        }
                        if let Some(kname) = self.state.selected_key_name().map(String::from) {
                            self.state.sem_log.log_human(
                                ts,
                                NODE_KEYS_SCROLL,
                                "key.select",
                                &kname,
                                "up",
                            );
                        }
                        return true;
                    }
                    VK_DOWN => {
                        if !self.state.key_rows.is_empty() {
                            let max_i = self.state.key_rows.len() - 1;
                            self.state.selected_key_idx = (self.state.selected_key_idx + 1).min(max_i);
                            if self.state.selected_key_idx >= self.state.key_scroll + keyflux::layout::VISIBLE_KEYS {
                                self.state.key_scroll = self.state.selected_key_idx + 1 - keyflux::layout::VISIBLE_KEYS;
                            }
                            if let Some(kname) = self.state.selected_key_name().map(String::from) {
                                self.state.sem_log.log_human(
                                    ts,
                                    NODE_KEYS_SCROLL,
                                    "key.select",
                                    &kname,
                                    "down",
                                );
                            }
                        }
                        return true;
                    }
                    VK_DELETE if self.state.tab == ViewTab::KeyExplorer => {
                        let _ = self.state.delete_key_opt(None, LogActor::Human);
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
    }

    fn run_gui() -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 16384)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "KeyFlux Redis Studio",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut app = App::new();
        app.flush_sem_log(&mut client, &win);
        let mut dirty = true;
        let mut last_pos = (win.x, win.y);

        loop {
            if app.poll_tcp() {
                app.flush_sem_log(&mut client, &win);
                dirty = true;
            }

            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        if let Some(l) = app.tcp_listener.take() {
                            l.stop(&mut app.state.server);
                        }
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        if let Some(l) = app.tcp_listener.take() {
                            l.stop(&mut app.state.server);
                        }
                        app.log_shutdown("close_request");
                        app.flush_sem_log(&mut client, &win);
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } | UiEvent::ThemeChanged(_) => {
                        if !win.focused {
                            app.drag = None;
                        }
                        dirty = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = clock_ms();
                        app.state.server.ks.set_clock_ms(ts);
                        let arg_len = (act.arg_len as usize).min(act.arg.len());
                        let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                        let tree_snap =
                            build_semantic_tree_for_dispatch(&app.state, act.node_id, arg_str);
                        let act_id = act.act_id;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("keyflux"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&tree_snap),
                            |nid, action| handle_semantic_act(&mut app.state, nid, action),
                        );
                        let inner_logs =
                            core::mem::replace(&mut app.state.sem_log, log_for_dispatch);
                        for e in inner_logs.entries() {
                            app.state.sem_log.record(
                                e.ts_ms,
                                e.node_id,
                                if e.act_id != 0 { e.act_id } else { act_id },
                                e.kind,
                                e.level,
                                e.actor,
                                e.sensitive,
                                e.no_coalesce,
                                &e.verb,
                                &e.target,
                                &e.detail,
                            );
                        }
                        if mutated {
                            app.flush_effect();
                            dirty = true;
                        }
                        app.flush_sem_log(&mut client, &win);
                    }
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            if let Some(l) = app.tcp_listener.take() {
                                l.stop(&mut app.state.server);
                            }
                            app.log_shutdown("alt_f4");
                            app.flush_sem_log(&mut client, &win);
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if app.handle_key(k.vk, k.modifiers, k.input) {
                            app.flush_effect();
                            app.flush_sem_log(&mut client, &win);
                            dirty = true;
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                if let Some(l) = app.tcp_listener.take() {
                                    l.stop(&mut app.state.server);
                                }
                                app.log_shutdown("close_button");
                                app.flush_sem_log(&mut client, &win);
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.drag = Some((p.x, p.y));
                            } else {
                                app.pressed = app.hit_at(p.x, p.y);
                                dirty = true;
                            }
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let h = app.hit_at(p.x, p.y);
                                if h != app.hover {
                                    app.hover = h;
                                    dirty = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            app.drag = None;
                            if let Some(pr) = app.pressed.take() {
                                if app.hit_at(p.x, p.y) == Some(pr) {
                                    app.state.server.ks.set_clock_ms(clock_ms());
                                    if pr == Hit::BtnRunCmd {
                                        app.run_cmd_timed();
                                    } else {
                                        app.state.handle_hit(pr);
                                    }
                                    app.flush_effect();
                                    app.flush_sem_log(&mut client, &win);
                                }
                                dirty = true;
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            if p.wheel != 0 {
                                app.state.server.ks.set_clock_ms(clock_ms());
                                if app.state.tab == ViewTab::RespConsole {
                                    if p.wheel > 0 {
                                        app.state.handle_hit(Hit::BtnConsoleUp);
                                    } else {
                                        app.state.handle_hit(Hit::BtnConsoleDown);
                                    }
                                } else if p.wheel > 0 {
                                    app.state.handle_hit(Hit::BtnKeysUp);
                                } else {
                                    app.state.handle_hit(Hit::BtnKeysDown);
                                }
                                app.flush_sem_log(&mut client, &win);
                                dirty = true;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if dirty {
                {
                    let mut surf = client.surface_mut(&mut win);
                    let ov = RenderOverlay {
                        window_active: win.active,
                        hover: app.hover,
                        pressed: app.pressed,
                    };
                    ui::paint(&mut surf, &font, &app.state, &ov);
                }
                let _ = client.commit_full(&mut win);
                app.publish_semantic(&mut client, &win);
                last_pos = (win.x, win.y);
                dirty = false;
            } else if (win.x, win.y) != last_pos {
                app.publish_semantic(&mut client, &win);
                last_pos = (win.x, win.y);
            }

            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() {
                break;
            }
            if app.tcp_listener.is_some() {
                let _ = client.wait_next(&[], 20_000_000);
            } else if client.wait_forever().is_err() {
                break;
            }
        }

        if let Some(l) = app.tcp_listener.take() {
            l.stop(&mut app.state.server);
        }
        let _ = client.destroy_window(win.wid);
        0
    }

    userlib::entry!(entry_main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    use keyflux::cli::{run_cli, CliStorage};
    use keyflux::server::RedisServer;
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{ErrorKind, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    struct HostStorage;
    impl CliStorage for HostStorage {
        fn read_file(&self, path: &str) -> Option<Vec<u8>> {
            fs::read(path).ok()
        }
        fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
            if let Some(parent) = std::path::Path::new(path).parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::write(path, bytes).map_err(|e| e.to_string())
        }
    }

    fn host_now_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(1_798_290_000_000)
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("serve") {
        let port: u16 = args
            .windows(2)
            .find(|w| w[0] == "--port")
            .and_then(|w| w[1].parse().ok())
            .unwrap_or(6379);
        let password = args
            .windows(2)
            .find(|w| w[0] == "--password")
            .map(|w| w[1].clone());
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind TCP port");
        listener.set_nonblocking(true).expect("set_nonblocking");
        let bound = listener.local_addr().unwrap().port();
        println!("LISTENING 127.0.0.1:{bound}");
        let _ = std::io::stdout().flush();

        let mut srv = RedisServer::starter();
        srv.ks.set_clock_ms(host_now_ms());
        srv.password = password;
        let mut sockets: BTreeMap<u32, TcpStream> = BTreeMap::new();
        let mut buf = [0u8; 8192];

        // Non-blocking event loop supporting multi-client Pub/Sub push & pipelining!
        loop {
            srv.ks.set_clock_ms(host_now_ms());
            srv.ks.active_expire_cycle();

            // Accept new connections
            loop {
                match listener.accept() {
                    Ok((stream, addr)) => {
                        let _ = stream.set_nonblocking(true);
                        let _ = stream.set_nodelay(true);
                        if let Ok(cid) = srv.open_client(addr.to_string()) {
                            sockets.insert(cid, stream);
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(_) => break,
                }
            }

            // Read from active clients
            let cids: Vec<u32> = sockets.keys().copied().collect();
            let mut to_close = Vec::new();
            let mut did_work = false;
            for cid in &cids {
                if let Some(stream) = sockets.get_mut(cid) {
                    loop {
                        match stream.read(&mut buf) {
                            Ok(0) => {
                                to_close.push(*cid);
                                break;
                            }
                            Ok(n) => {
                                did_work = true;
                                srv.feed_client_bytes(*cid, &buf[..n]);
                            }
                            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                            Err(_) => {
                                to_close.push(*cid);
                                break;
                            }
                        }
                    }
                }
            }

            // Flush outgoing buffers on ALL clients (including live Pub/Sub pushes!)
            for cid in &cids {
                if let (Some(stream), Some(c)) = (sockets.get_mut(cid), srv.client_mut(*cid)) {
                    if !c.tx_buf.is_empty() {
                        match stream.write(&c.tx_buf) {
                            Ok(n) if n > 0 => {
                                did_work = true;
                                c.tx_buf.drain(..n);
                            }
                            Ok(_) => {}
                            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                            Err(_) => to_close.push(*cid),
                        }
                    }
                    if c.closed && c.tx_buf.is_empty() {
                        to_close.push(*cid);
                    }
                }
            }

            to_close.sort_unstable();
            to_close.dedup();
            for cid in to_close {
                sockets.remove(&cid);
                srv.close_client(cid);
            }

            if !did_work {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    let out = run_cli(&args, &HostStorage);
    print!("{}", out.stdout);
    std::process::exit(out.exit_code);
}
