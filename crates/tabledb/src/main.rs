//! `tabledb.elf` — Dual-mode FreeModOS TableDB v1.0.0 (GUI Studio + CLI + TCP MySQL :3306 Server).
//!
//! - Without args (or `--gui`): opens the 5-tab native `uitk` + `app-semantic` Studio (`960x620`)
//!   with embedded non-blocking TCP MySQL :3306 server toggle, MVCC multi-connection locks, and
//!   SQLite3 bidirectional B-tree persistence + CRC32C WAL.
//! - With CLI args (`exec`, `inspect`, `dump-sql`, `checkpoint`, `test-mvcc`, `serve`, `client`,
//!   `loopback-test`, `version`, `help`): runs headless CLI for shell & AI agents.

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
    use tabledb::{
        cli::{
            flush_server_to_storage, load_server_from_storage, run_cli, split_cli_args,
            wal_path_for_db,
        },
        engine::{
            AppEffect, DiscoveredKind, StatusTone, TableDbState, EXPORT_CSV_PATH, EXPORT_SQL_PATH,
            SQL_MAX_BYTES, WORKSPACE_DB_PATH,
        },
        fs_os::{self, OsStorage},
        layout::{FocusTarget, Hit, ViewMode, WIN_H, WIN_W, WIN_X, WIN_Y},
        mysql_wire::{
            build_client_handshake_response, build_client_query, build_client_quit,
            parse_handshake_v10, pop_packet, try_decode_server_reply, MysqlReply, WireLogEntry,
        },
        net_os::{run_mysql_tcp_query, TcpMysqlListener, DEFAULT_MYSQL_PORT},
        semantic::{
            build_semantic_tree, build_semantic_tree_for_dispatch, handle_semantic_act,
            NODE_BTN_RUN_SQL, NODE_INPUT_SQL, NODE_MAIN_SCROLL,
        },
        sql::format_bytes,
        ui::{self, RenderOverlay},
    };
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::{io, syscall};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB,
        VK_UP, WS_VISIBLE,
    };

    const VK_F2: u16 = 0x71;
    const VK_C: u16 = 0x43;
    const VK_E: u16 = 0x45;
    const VK_L: u16 = 0x4C;
    const VK_O: u16 = 0x4F;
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
            if first.ends_with("tabledb") || first.ends_with("tabledb.elf") {
                args.remove(0);
            }
        }
        if args.is_empty() || args.first().map(String::as_str) == Some("--gui") {
            return run_gui();
        }

        // Bare-metal network CLI commands (`serve`, `client`, `loopback-test`)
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
        let mut port = DEFAULT_MYSQL_PORT;
        let mut bind_ip = [127, 0, 0, 1];
        let mut db_path = String::from(WORKSPACE_DB_PATH);
        let mut max_queries: u64 = 0; // 0 = unlimited
        let mut i = 0usize;
        while i < args.len() {
            match args[i].as_str() {
                "--port" if i + 1 < args.len() => {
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
                "--db" if i + 1 < args.len() => {
                    db_path = args[i + 1].clone();
                    i += 2;
                }
                "--max-queries" if i + 1 < args.len() => {
                    if let Ok(n) = args[i + 1].parse::<u64>() {
                        max_queries = n;
                    }
                    i += 2;
                }
                _ => i += 1,
            }
        }

        let storage = OsStorage;
        let mut srv = load_server_from_storage(&storage, &db_path);
        let mut listener = match TcpMysqlListener::start(bind_ip, port) {
            Ok(l) => l,
            Err(e) => {
                write_stdout(&format!("ERROR: {e}\n"));
                return 1;
            }
        };
        write_stdout(&format!(
            "TableDB MySQL v10 Server listening on tcp://{} (db={db_path})\n",
            listener.bind_label()
        ));

        loop {
            let logs = listener.poll_once(&mut srv);
            for l in &logs {
                write_stdout(&format!("[#{} {}] {}\n", l.session_id, l.peer, l.summary));
            }
            if srv.dirty_for_sqlite_flush {
                let _ = flush_server_to_storage(&storage, &mut srv, &db_path, false);
            }
            if max_queries > 0 && listener.total_queries >= max_queries && listener.conns.is_empty()
            {
                break;
            }
            let _ = syscall::sleep_ticks(1);
        }
        listener.stop(&mut srv);
        0
    }

    fn run_cli_client(args: &[String]) -> i32 {
        let mut port = DEFAULT_MYSQL_PORT;
        let mut user = String::from("root");
        let mut db = String::from("tabledb");
        let mut sql_parts = Vec::new();
        let mut i = 0usize;
        while i < args.len() {
            match args[i].as_str() {
                "--port" | "-P" if i + 1 < args.len() => {
                    if let Ok(p) = args[i + 1].parse::<u16>() {
                        port = p;
                    }
                    i += 2;
                }
                "--user" | "-u" if i + 1 < args.len() => {
                    user = args[i + 1].clone();
                    i += 2;
                }
                "--db" | "-D" if i + 1 < args.len() => {
                    db = args[i + 1].clone();
                    i += 2;
                }
                other => {
                    sql_parts.push(other);
                    i += 1;
                }
            }
        }
        if sql_parts.is_empty() {
            write_stdout("ERROR: Usage: tabledb client [--port 3306] \"<SQL>\"\n");
            return 1;
        }
        let sql = sql_parts.join(" ");
        match run_mysql_tcp_query([127, 0, 0, 1], port, &user, &db, &sql) {
            Ok((ver, reply)) => {
                write_stdout(&format!("Connected to {ver} on 127.0.0.1:{port}\n"));
                match reply {
                    MysqlReply::Ok {
                        affected_rows,
                        last_insert_id,
                        ..
                    } => {
                        write_stdout(&format!(
                            "Query OK, {affected_rows} row(s) affected (last_insert_id={last_insert_id})\n"
                        ));
                        0
                    }
                    MysqlReply::Err {
                        code,
                        sql_state,
                        message,
                    } => {
                        write_stdout(&format!("ERROR {code} ({sql_state}): {message}\n"));
                        1
                    }
                    MysqlReply::ResultSet { columns, rows } => {
                        write_stdout(&format!("{}\n", columns.join(" | ")));
                        for row in &rows {
                            let cells: Vec<&str> = row
                                .iter()
                                .map(|c| c.as_deref().unwrap_or("NULL"))
                                .collect();
                            write_stdout(&format!("{}\n", cells.join(" | ")));
                        }
                        write_stdout(&format!("-- {} row(s)\n", rows.len()));
                        0
                    }
                }
            }
            Err(e) => {
                write_stdout(&format!("ERROR: {e}\n"));
                1
            }
        }
    }

    /// Real bare-metal loopback TCP MySQL v10 test: opens a live `netsrv` listener on
    /// `127.0.0.1:<port>`, connects TWO concurrent TCP clients over kernel loopback, verifies
    /// Handshake v10 + `SELECT @@version` + multi-writer row-lock concurrency + `ERR 1205`!
    fn run_cli_loopback_test(args: &[String]) -> i32 {
        let port = if args.first().map(String::as_str) == Some("--port") {
            args.get(1)
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(13306)
        } else {
            13306
        };
        let mut srv = tabledb::session::DbServer::starter();
        let mut listener = match TcpMysqlListener::start([127, 0, 0, 1], port) {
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
        listener: &mut TcpMysqlListener,
        srv: &mut tabledb::session::DbServer,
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
        let mut buf = [0u8; 4096];

        // Pump listener until both clients receive Handshake v10
        let mut ver1 = String::new();
        let mut got_hs2 = false;
        for _ in 0..200 {
            let _ = listener.poll_once(srv);
            if ver1.is_empty() {
                if let Ok(Some(n)) = cli.recv(s1, &mut buf, true) {
                    rx1.extend_from_slice(&buf[..n]);
                }
                if let Some((_, pl)) = pop_packet(&mut rx1) {
                    if let Some((v, _)) = parse_handshake_v10(&pl) {
                        ver1 = v;
                    }
                }
            }
            if !got_hs2 {
                if let Ok(Some(n)) = cli.recv(s2, &mut buf, true) {
                    rx2.extend_from_slice(&buf[..n]);
                }
                if let Some((_, pl)) = pop_packet(&mut rx2) {
                    if parse_handshake_v10(&pl).is_some() {
                        got_hs2 = true;
                    }
                }
            }
            if !ver1.is_empty() && got_hs2 {
                break;
            }
            let _ = syscall::sleep_ticks(1);
        }
        if ver1.is_empty() || !got_hs2 {
            cli.close(s1);
            cli.close(s2);
            return Err(String::from("TCP loopback handshake timeout"));
        }

        // Authenticate both clients
        let hr = build_client_handshake_response("root", "tabledb", true);
        let _ = cli.send_nb(s1, &hr);
        let _ = cli.send_nb(s2, &hr);
        let r_auth1 = pump_until_reply(listener, srv, &cli, s1, &mut rx1)?;
        let r_auth2 = pump_until_reply(listener, srv, &cli, s2, &mut rx2)?;
        if !matches!(r_auth1, MysqlReply::Ok { .. }) || !matches!(r_auth2, MysqlReply::Ok { .. }) {
            cli.close(s1);
            cli.close(s2);
            return Err(String::from("Handshake auth failed"));
        }

        // Create isolated scratch table so probe never collides with open user locks on `apps`
        let _ = cli.send_nb(
            s1,
            &build_client_query("DROP TABLE IF EXISTS _tcp_probe; CREATE TABLE _tcp_probe (id INT PRIMARY KEY, rating DECIMAL(4,1)); INSERT INTO _tcp_probe VALUES (1, 1.0), (2, 1.0)"),
        );
        let _ = pump_until_reply(listener, srv, &cli, s1, &mut rx1)?;

        // Run concurrent transactions over TWO REAL TCP loopback sockets!
        let _ = cli.send_nb(s1, &build_client_query("BEGIN"));
        let _ = pump_until_reply(listener, srv, &cli, s1, &mut rx1)?;
        let _ = cli.send_nb(s2, &build_client_query("BEGIN"));
        let _ = pump_until_reply(listener, srv, &cli, s2, &mut rx2)?;

        let _ = cli.send_nb(s1, &build_client_query("UPDATE _tcp_probe SET rating = 5.0 WHERE id = 1"));
        let _ = pump_until_reply(listener, srv, &cli, s1, &mut rx1)?;
        let _ = cli.send_nb(s2, &build_client_query("UPDATE _tcp_probe SET rating = 4.2 WHERE id = 2"));
        let _ = pump_until_reply(listener, srv, &cli, s2, &mut rx2)?;

        // S2 probes row 1 locked by S1 -> MySQL ERR 1205 over TCP!
        let _ = cli.send_nb(s2, &build_client_query("UPDATE _tcp_probe SET rating = 1.0 WHERE id = 1"));
        let conflict = pump_until_reply(listener, srv, &cli, s2, &mut rx2)?;
        let got_1205 = matches!(conflict, MysqlReply::Err { code: 1205, .. });

        let _ = cli.send_nb(s1, &build_client_query("COMMIT"));
        let _ = pump_until_reply(listener, srv, &cli, s1, &mut rx1)?;
        let _ = cli.send_nb(s2, &build_client_query("COMMIT"));
        let _ = pump_until_reply(listener, srv, &cli, s2, &mut rx2)?;

        let _ = cli.send_nb(
            s1,
            &build_client_query("SELECT id, rating FROM _tcp_probe ORDER BY id"),
        );
        let verify = pump_until_reply(listener, srv, &cli, s1, &mut rx1)?;
        let _ = cli.send_nb(s1, &build_client_query("DROP TABLE IF EXISTS _tcp_probe"));
        let _ = pump_until_reply(listener, srv, &cli, s1, &mut rx1)?;
        let _ = cli.send_nb(s1, &build_client_quit());
        let _ = cli.send_nb(s2, &build_client_quit());
        let _ = listener.poll_once(srv);
        cli.close(s1);
        cli.close(s2);

        if !got_1205 {
            return Err(format!("Expected MySQL ERR 1205 over TCP, got {conflict:?}"));
        }
        match verify {
            MysqlReply::ResultSet { rows, .. }
                if rows.len() == 2
                    && rows[0][1].as_deref() == Some("5.0")
                    && rows[1][1].as_deref() == Some("4.2") =>
            {
                Ok(format!(
                    "tcp://127.0.0.1:{port} | {ver1} | 2 concurrent TCP clients | row1=5.0 row2=4.2 | ERR 1205 verified"
                ))
            }
            other => Err(format!("Unexpected SELECT result over TCP: {other:?}")),
        }
    }

    fn pump_until_reply(
        listener: &mut TcpMysqlListener,
        srv: &mut tabledb::session::DbServer,
        cli: &fmnet::NetClient,
        sock: u32,
        rx: &mut Vec<u8>,
    ) -> Result<MysqlReply, String> {
        let mut buf = [0u8; 4096];
        for _ in 0..250 {
            let _ = listener.poll_once(srv);
            if let Ok(Some(n)) = cli.recv(sock, &mut buf, true) {
                rx.extend_from_slice(&buf[..n]);
            }
            if let Some(rep) = try_decode_server_reply(rx, true) {
                return Ok(rep);
            }
            let _ = syscall::sleep_ticks(1);
        }
        Err(String::from("TCP loopback reply timeout"))
    }

    struct App {
        state: TableDbState,
        mysql_listener: Option<TcpMysqlListener>,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        semantic_hash: u64,
    }

    impl App {
        fn new() -> Box<Self> {
            fs_os::seed_sample_db();
            let discovered = fs_os::scan_home_db_files();
            let mut state = TableDbState::new(discovered);
            let ts = clock_ms();
            state.set_clock_ms(ts);
            // If a persisted workspace.db already exists, load it cleanly on boot!
            if let Some(bytes) = fs_os::read_file_bytes(WORKSPACE_DB_PATH) {
                if tabledb::sqlite_fmt::is_sqlite3_bytes(&bytes) {
                    if state.load_sqlite_file_bytes("workspace.db", WORKSPACE_DB_PATH, &bytes) {
                        state.sem_log.log_file(
                            ts,
                            LogActor::App,
                            "db.load",
                            WORKSPACE_DB_PATH,
                            &format!("{} bytes", bytes.len()),
                        );
                    }
                    let wp = wal_path_for_db(WORKSPACE_DB_PATH);
                    if let Some(wal_bytes) = fs_os::read_file_bytes(&wp) {
                        if let Ok(rec) = state.server.recover_from_wal_bytes(&wal_bytes) {
                            if !rec.frames.is_empty() {
                                state.refresh_active_table_view();
                                state.set_status(
                                    StatusTone::Ok,
                                    format!("Recovered workspace.db + {} CRC32C WAL frame(s)", rec.frames.len()),
                                );
                                state.sem_log.log_file(
                                    ts,
                                    LogActor::App,
                                    "wal.recover",
                                    &wp,
                                    &format!("{} frames", rec.frames.len()),
                                );
                            }
                        }
                    }
                }
            }
            Box::new(Self {
                state,
                mysql_listener: None,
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
            self.state.set_clock_ms(ts);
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
                "tabledb",
                reason,
            );
        }

        fn run_sql_timed(&mut self) {
            self.state.set_clock_ms(clock_ms());
            let t0 = syscall::clock_ns();
            let _ = self.state.run_sql_with_actor(0, LogActor::Human);
            let elapsed_us = syscall::clock_ns().saturating_sub(t0) / 1000;
            self.state.result.elapsed_us = elapsed_us;
            if self.state.status_tone != StatusTone::Error {
                self.state.exec_status = self.state.result.format_timing();
            }
            self.sync_wal_if_dirty();
        }

        fn sync_wal_if_dirty(&mut self) {
            if self.state.server.dirty_for_sqlite_flush {
                let ts = clock_ms();
                let wp = wal_path_for_db(&self.state.active_db_path);
                match fs_os::write_file_bytes(&wp, &self.state.server.wal.buffer) {
                    Ok(_) => {
                        self.state.sem_log.log_file(
                            ts,
                            LogActor::App,
                            "wal.flush",
                            &wp,
                            &format!("{} bytes", self.state.server.wal.buffer.len()),
                        );
                    }
                    Err(e) => {
                        self.state.sem_log.log_error(ts, 0, "wal.flush", &wp, &e);
                    }
                }
            }
        }

        fn poll_mysql_server(&mut self) -> bool {
            let Some(ref mut listener) = self.mysql_listener else {
                return false;
            };
            let ts = clock_ms();
            self.state.set_clock_ms(ts);
            let logs = listener.poll_once(&mut self.state.server);
            for l in &logs {
                if l.is_error {
                    self.state
                        .sem_log
                        .log_error(ts, 0, "mysql.err", &l.peer, &l.summary);
                } else {
                    self.state.sem_log.log_net(
                        ts,
                        "mysql.query",
                        &l.peer,
                        &format!("#{} {}", l.session_id, l.summary),
                    );
                }
            }
            let changed = !logs.is_empty()
                || self.state.mysql_tcp_clients != listener.conns.len()
                || self.state.mysql_packets_rx != listener.total_packets_rx
                || self.state.mysql_packets_tx != listener.total_packets_tx;
            self.state.mysql_tcp_clients = listener.conns.len();
            self.state.mysql_total_accepted = listener.total_accepted;
            self.state.mysql_packets_rx = listener.total_packets_rx;
            self.state.mysql_packets_tx = listener.total_packets_tx;
            self.state.mysql_queries = listener.total_queries;
            self.state.push_wire_logs(logs);
            self.sync_wal_if_dirty();
            changed
        }

        fn flush_effect(&mut self) {
            let Some(eff) = self.state.take_effect() else {
                return;
            };
            let ts = clock_ms();
            self.state.set_clock_ms(ts);
            let storage = OsStorage;
            match eff {
                AppEffect::SaveSqliteDb => {
                    let path = self.state.active_db_path.clone();
                    match flush_server_to_storage(&storage, &mut self.state.server, &path, true) {
                        Ok(bytes) => {
                            self.state.discovered_files = fs_os::scan_home_db_files();
                            self.state.exec_status = format!("Saved {}", format_bytes(bytes as u64));
                            self.state.set_status(
                                StatusTone::Ok,
                                format!("Saved SQLite3 B-tree ({}) to {path} & checkpointed WAL", format_bytes(bytes as u64)),
                            );
                            self.state.sem_log.log_file(
                                ts,
                                LogActor::App,
                                "db.save",
                                &path,
                                &format!("{} bytes", bytes),
                            );
                        }
                        Err(e) => {
                            self.state.sem_log.log_error(ts, 0, "db.save", &path, &e);
                            self.state.set_status(StatusTone::Error, format!("Save .db failed: {e}"));
                        }
                    }
                }
                AppEffect::CheckpointWal => {
                    let path = self.state.active_db_path.clone();
                    let frames = self.state.server.wal.frames_since_checkpoint;
                    match flush_server_to_storage(&storage, &mut self.state.server, &path, true) {
                        Ok(bytes) => {
                            self.state.exec_status = format!("WAL 0 ({frames} flushed)");
                            self.state.set_status(
                                StatusTone::Ok,
                                format!("Checkpointed {frames} WAL frame(s) -> {path} ({})", format_bytes(bytes as u64)),
                            );
                            self.state.sem_log.log_file(
                                ts,
                                LogActor::App,
                                "wal.checkpoint",
                                &path,
                                &format!("{frames} frames -> {} bytes", bytes),
                            );
                        }
                        Err(e) => {
                            self.state.sem_log.log_error(ts, 0, "wal.checkpoint", &path, &e);
                            self.state.set_status(StatusTone::Error, format!("Checkpoint failed: {e}"));
                        }
                    }
                }
                AppEffect::ExportCsv => {
                    let csv = self.state.build_export_csv_text();
                    match fs_os::export_csv(&csv) {
                        Ok(bytes) => {
                            self.state.discovered_files = fs_os::scan_home_db_files();
                            self.state.exec_status = format!("Exported {}", format_bytes(bytes as u64));
                            self.state.set_status(
                                StatusTone::Ok,
                                format!(
                                    "Exported {} rows ({}) to {EXPORT_CSV_PATH}",
                                    self.state.result.rows.len(),
                                    format_bytes(bytes as u64)
                                ),
                            );
                            self.state.sem_log.log_file(
                                ts,
                                LogActor::App,
                                "export.csv",
                                EXPORT_CSV_PATH,
                                &format!("{} rows, {} bytes", self.state.result.rows.len(), bytes),
                            );
                        }
                        Err(e) => {
                            self.state.sem_log.log_error(ts, 0, "export.csv", EXPORT_CSV_PATH, &e);
                            self.state.set_status(StatusTone::Error, format!("Export CSV failed: {e}"));
                        }
                    }
                }
                AppEffect::ExportSqlDump => {
                    let dump = self.state.server.db.export_sql_dump();
                    match fs_os::export_sql_dump(&dump) {
                        Ok(bytes) => {
                            self.state.exec_status = format!("Dump {}", format_bytes(bytes as u64));
                            self.state.set_status(
                                StatusTone::Ok,
                                format!("Exported MySQL/SQLite dump ({}) to {EXPORT_SQL_PATH}", format_bytes(bytes as u64)),
                            );
                            self.state.sem_log.log_file(
                                ts,
                                LogActor::App,
                                "export.sql",
                                EXPORT_SQL_PATH,
                                &format!("{} bytes", bytes),
                            );
                        }
                        Err(e) => {
                            self.state.sem_log.log_error(ts, 0, "export.sql", EXPORT_SQL_PATH, &e);
                            self.state.set_status(StatusTone::Error, format!("Export SQL failed: {e}"));
                        }
                    }
                }
                AppEffect::ScanHomeFiles => {
                    fs_os::seed_sample_db();
                    self.state.discovered_files = fs_os::scan_home_db_files();
                    self.state.set_status(
                        StatusTone::Info,
                        format!("Found {} database/CSV file(s) in /home.", self.state.discovered_files.len()),
                    );
                    self.state.sem_log.log_file(
                        ts,
                        LogActor::App,
                        "files.scan",
                        "/home",
                        &format!("{} files", self.state.discovered_files.len()),
                    );
                }
                AppEffect::OpenDiscoveredFile(idx) => {
                    let Some(entry) = self.state.discovered_files.get(idx).cloned() else {
                        return;
                    };
                    let Some(bytes) = fs_os::read_file_bytes(&entry.path) else {
                        self.state.sem_log.log_error(ts, 0, "file.open", &entry.path, "read failed");
                        self.state.set_status(StatusTone::Error, format!("Could not read {}.", entry.path));
                        return;
                    };
                    match entry.kind {
                        DiscoveredKind::Sqlite3 => {
                            if self.state.load_sqlite_file_bytes(&entry.name, &entry.path, &bytes) {
                                self.state.sem_log.log_file(ts, LogActor::App, "db.open", &entry.path, &format!("{} bytes", bytes.len()));
                            }
                        }
                        DiscoveredKind::Csv | DiscoveredKind::Tsv => {
                            let text = String::from_utf8_lossy(&bytes).into_owned();
                            if self.state.load_delimited_file_text(&entry.name, &text) {
                                self.state.sem_log.log_file(ts, LogActor::App, "csv.import", &entry.path, &format!("{} bytes", bytes.len()));
                            }
                        }
                    }
                }
                AppEffect::StartMysqlServer(port) => {
                    if let Some(old) = self.mysql_listener.take() {
                        old.stop(&mut self.state.server);
                    }
                    match TcpMysqlListener::start([127, 0, 0, 1], port) {
                        Ok(listener) => {
                            let bind_lbl = listener.bind_label();
                            self.state.mysql_bind_addr = bind_lbl.clone();
                            self.state.mysql_port = listener.bound_port;
                            self.state.mysql_running = true;
                            self.state.exec_status = format!(":{} ONLINE", listener.bound_port);
                            self.state.push_wire_logs(alloc::vec![WireLogEntry {
                                session_id: 0,
                                peer: bind_lbl.clone(),
                                summary: String::from("LISTENING MySQL Wire Protocol v10 (8.0.39-TableDB)"),
                                is_error: false,
                            }]);
                            self.state.set_status(
                                StatusTone::Ok,
                                format!("MySQL v10 Server ONLINE on tcp://{bind_lbl}"),
                            );
                            self.state.sem_log.log_net(ts, "mysql.start", &bind_lbl, "listening");
                            self.mysql_listener = Some(listener);
                        }
                        Err(e) => {
                            self.state.mysql_running = false;
                            self.state.sem_log.log_error(ts, 0, "mysql.start", &format!(":{port}"), &e);
                            self.state.set_status(StatusTone::Error, format!("Start MySQL :3306 failed: {e}"));
                        }
                    }
                }
                AppEffect::StopMysqlServer => {
                    if let Some(old) = self.mysql_listener.take() {
                        old.stop(&mut self.state.server);
                    }
                    self.state.mysql_running = false;
                    self.state.mysql_tcp_clients = 0;
                    self.state.exec_status = String::from(":3306 OFF");
                    self.state.set_status(StatusTone::Info, "MySQL :3306 Server stopped.");
                    self.state.sem_log.log_net(ts, "mysql.stop", &self.state.mysql_bind_addr.clone(), "stopped");
                }
                AppEffect::RunMysqlSelfTest => {
                    // Start server automatically if stopped, then execute live TCP loopback probe!
                    if self.mysql_listener.is_none() {
                        if let Ok(listener) = TcpMysqlListener::start([127, 0, 0, 1], self.state.mysql_port) {
                            self.state.mysql_bind_addr = listener.bind_label();
                            self.state.mysql_port = listener.bound_port;
                            self.state.mysql_running = true;
                            self.mysql_listener = Some(listener);
                        }
                    }
                    if let Some(ref mut listener) = self.mysql_listener {
                        let port = listener.bound_port;
                        match exec_live_loopback_probe(listener, &mut self.state.server, port) {
                            Ok(summary) => {
                                self.state.mysql_total_accepted = listener.total_accepted;
                                self.state.mysql_packets_rx = listener.total_packets_rx;
                                self.state.mysql_packets_tx = listener.total_packets_tx;
                                self.state.mysql_queries = listener.total_queries;
                                self.state.push_wire_logs(alloc::vec![WireLogEntry {
                                    session_id: 0,
                                    peer: format!("127.0.0.1:{port}"),
                                    summary: format!("SELF-TEST PASS: {summary}"),
                                    is_error: false,
                                }]);
                                self.state.exec_status = String::from("TCP :3306 PASS");
                                self.state.set_status(StatusTone::Ok, format!("Live TCP Self-Test PASS: {summary}"));
                                self.state.sem_log.log_net(ts, "mysql.selftest", &format!("127.0.0.1:{port}"), "PASS");
                            }
                            Err(e) => {
                                self.state.sem_log.log_error(ts, 0, "mysql.selftest", &format!("127.0.0.1:{port}"), &e);
                                self.state.set_status(StatusTone::Error, format!("TCP Self-Test failed: {e}"));
                            }
                        }
                    } else {
                        self.state.sem_log.log_error(ts, 0, "mysql.selftest", ":3306", "bind failed");
                        self.state.set_status(StatusTone::Error, "Cannot bind TCP listener on netsrv");
                    }
                }
            }
        }

        fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
            let table_count = self
                .state
                .visible_db()
                .tables
                .len()
                .saturating_sub(self.state.table_scroll);
            let vis_rows = self.state.visible_grid_row_count();
            let vis_schema = self
                .state
                .active_table()
                .map(|t| t.columns.len())
                .unwrap_or(0);
            let vis_files = self.state.discovered_files.len();
            let vis_sessions = self.state.server.sessions.len();
            self.state.layout.hit_test(
                x,
                y,
                self.state.mode,
                self.state.file_picker_open,
                table_count,
                vis_rows,
                vis_schema,
                vis_files,
                vis_sessions,
                self.state.can_delete_selected_row(),
            )
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ts = clock_ms();
            self.state.set_clock_ms(ts);
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;

            if alt {
                match vk {
                    0x31 => {
                        self.state.set_mode(ViewMode::BrowseData);
                        self.state.sem_log.log_human(ts, tabledb::semantic::NODE_TAB_BROWSE, "shortcut", "Alt+1", "browse");
                        return true;
                    }
                    0x32 => {
                        self.state.set_mode(ViewMode::ExecuteSql);
                        self.state.sem_log.log_human(ts, tabledb::semantic::NODE_TAB_SQL, "shortcut", "Alt+2", "sql");
                        return true;
                    }
                    0x33 => {
                        self.state.set_mode(ViewMode::SessionsLocks);
                        self.state.sem_log.log_human(ts, tabledb::semantic::NODE_TAB_LOCKS, "shortcut", "Alt+3", "locks");
                        return true;
                    }
                    0x34 => {
                        self.state.set_mode(ViewMode::MysqlServer);
                        self.state.sem_log.log_human(ts, tabledb::semantic::NODE_TAB_MYSQL, "shortcut", "Alt+4", "mysql");
                        return true;
                    }
                    0x35 => {
                        self.state.set_mode(ViewMode::TableSchema);
                        self.state.sem_log.log_human(ts, tabledb::semantic::NODE_TAB_SCHEMA, "shortcut", "Alt+5", "schema");
                        return true;
                    }
                    _ => {}
                }
            }

            if vk == VK_F2 {
                self.state.focus = FocusTarget::SqlEditor;
                self.state.sem_log.log_human(ts, NODE_INPUT_SQL, "focus", "SQL Editor", "F2");
                return true;
            }
            if vk == VK_ESCAPE {
                if self.state.file_picker_open {
                    self.state.file_picker_open = false;
                } else {
                    self.state.focus = FocusTarget::Grid;
                }
                self.state.sem_log.log_human(ts, NID_APP_CTL, "shortcut", "Esc", "focus_grid");
                return true;
            }
            if vk == VK_TAB {
                self.state.focus = if self.state.focus == FocusTarget::SqlEditor {
                    FocusTarget::Grid
                } else {
                    FocusTarget::SqlEditor
                };
                return true;
            }

            if ctrl {
                match vk {
                    VK_RETURN => {
                        self.run_sql_timed();
                        self.state.sem_log.log_human(ts, NODE_BTN_RUN_SQL, "shortcut", "Ctrl+Enter", "run_sql");
                        return true;
                    }
                    VK_S => {
                        self.state.request_save_db();
                        self.state.sem_log.log_human(ts, tabledb::semantic::NODE_BTN_SAVE_DB, "shortcut", "Ctrl+S", "save_db");
                        return true;
                    }
                    VK_O => {
                        self.state.toggle_file_picker();
                        self.state.sem_log.log_human(ts, tabledb::semantic::NODE_BTN_OPEN_DB, "shortcut", "Ctrl+O", "file_picker");
                        return true;
                    }
                    VK_E => {
                        self.state.request_export_csv();
                        self.state.sem_log.log_human(ts, tabledb::semantic::NODE_BTN_EXPORT_CSV, "shortcut", "Ctrl+E", "export_csv");
                        return true;
                    }
                    VK_L => {
                        self.state.clear_sql();
                        self.state.sem_log.log_human(ts, tabledb::semantic::NODE_BTN_CLEAR_SQL, "shortcut", "Ctrl+L", "clear_sql");
                        return true;
                    }
                    VK_C => {
                        let copy_text = if self.state.focus == FocusTarget::SqlEditor {
                            self.state.sql_query.clone()
                        } else if self.state.mode == ViewMode::TableSchema {
                            self.state
                                .active_table()
                                .map(|t| t.create_sql())
                                .unwrap_or_default()
                        } else {
                            self.state.build_export_csv_text()
                        };
                        if !copy_text.is_empty() {
                            let _ = clipboard::session_set_text(&copy_text);
                            self.state.set_status(StatusTone::Ok, "Copied to clipboard.");
                            self.state.sem_log.log_human(ts, NID_APP_CTL, "shortcut", "Ctrl+C", "copied");
                        }
                        return true;
                    }
                    VK_V => {
                        if let Some(clip) = clipboard::session_get_text() {
                            if !clip.is_empty() {
                                self.state.focus = FocusTarget::SqlEditor;
                                self.state.insert_sql_str(&clip);
                                self.state.sem_log.log_human(ts, NODE_INPUT_SQL, "paste", "SQL Editor", "clipboard");
                            }
                        }
                        return true;
                    }
                    _ => {}
                }
            }

            if self.state.focus == FocusTarget::SqlEditor {
                match vk {
                    VK_RETURN => {
                        if self.state.mode == ViewMode::BrowseData {
                            self.run_sql_timed();
                        } else {
                            self.state.insert_sql_char('\n');
                        }
                        return true;
                    }
                    VK_BACK => {
                        self.state.backspace_sql();
                        self.state.sem_log.log_human(ts, NODE_INPUT_SQL, "edit", "SQL Editor", "backspace");
                        return true;
                    }
                    VK_DELETE => {
                        self.state.delete_sql_forward();
                        self.state.sem_log.log_human(ts, NODE_INPUT_SQL, "edit", "SQL Editor", "delete");
                        return true;
                    }
                    VK_LEFT => {
                        self.state.sql_caret = self.state.sql_caret.saturating_sub(1);
                        return true;
                    }
                    VK_RIGHT => {
                        self.state.sql_caret =
                            (self.state.sql_caret + 1).min(self.state.sql_query.len());
                        return true;
                    }
                    VK_HOME => {
                        self.state.sql_caret = 0;
                        return true;
                    }
                    VK_END => {
                        self.state.sql_caret = self.state.sql_query.len();
                        return true;
                    }
                    _ => {
                        if let Some(ch) = key_char(vk, mods, input)
                            .or_else(|| vk_to_ascii(vk, mods).map(|b| b as char))
                        {
                            if ch >= ' ' && self.state.sql_query.len() < SQL_MAX_BYTES {
                                self.state.insert_sql_char(ch);
                                self.state.sem_log.log_human(ts, NODE_INPUT_SQL, "edit", "SQL Editor", "typing");
                                return true;
                            }
                        }
                    }
                }
            } else {
                match vk {
                    VK_UP => {
                        self.state.move_row_selection(-1);
                        self.state.sem_log.log_human(ts, NODE_MAIN_SCROLL, "navigate", "Grid", "up");
                        return true;
                    }
                    VK_DOWN => {
                        self.state.move_row_selection(1);
                        self.state.sem_log.log_human(ts, NODE_MAIN_SCROLL, "navigate", "Grid", "down");
                        return true;
                    }
                    VK_PRIOR => {
                        self.state.move_row_selection(-6);
                        self.state.sem_log.log_human(ts, NODE_MAIN_SCROLL, "scroll", "Grid", "page_up");
                        return true;
                    }
                    VK_NEXT => {
                        self.state.move_row_selection(6);
                        self.state.sem_log.log_human(ts, NODE_MAIN_SCROLL, "scroll", "Grid", "page_down");
                        return true;
                    }
                    VK_HOME => {
                        self.state.selected_row = 0;
                        self.state.ensure_selected_visible();
                        self.state.sem_log.log_human(ts, NODE_MAIN_SCROLL, "scroll", "Grid", "top");
                        return true;
                    }
                    VK_END => {
                        let last = self.state.result.rows.len().saturating_sub(1);
                        self.state.selected_row = last;
                        self.state.ensure_selected_visible();
                        self.state.sem_log.log_human(ts, NODE_MAIN_SCROLL, "scroll", "Grid", "bottom");
                        return true;
                    }
                    VK_DELETE if self.state.mode == ViewMode::BrowseData => {
                        let _ = self.state.delete_selected_row();
                        self.state.sem_log.log_human(ts, tabledb::semantic::NODE_BTN_DELETE_ROW, "shortcut", "Delete", "row");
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
            "TableDB SQL Studio",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut app = App::new();
        app.flush_sem_log(&mut client, &win);
        let mut dirty = true;
        let mut last_pos = (win.x, win.y);

        loop {
            if app.poll_mysql_server() {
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
                        if let Some(listener) = app.mysql_listener.take() {
                            listener.stop(&mut app.state.server);
                        }
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        if let Some(listener) = app.mysql_listener.take() {
                            listener.stop(&mut app.state.server);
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
                        app.state.set_clock_ms(ts);
                        let nid_captured = act.node_id;
                        let act_id = act.act_id;
                        let arg_len = (act.arg_len as usize).min(act.arg.len());
                        let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                        let tree_snap =
                            build_semantic_tree_for_dispatch(&app.state, act.node_id, arg_str);
                        let mut log_for_dispatch = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("tabledb"),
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
                            if nid_captured == NODE_BTN_RUN_SQL || nid_captured == NID_APP_CTL {
                                app.sync_wal_if_dirty();
                            }
                            app.flush_effect();
                            dirty = true;
                        }
                        app.flush_sem_log(&mut client, &win);
                    }
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            if let Some(listener) = app.mysql_listener.take() {
                                listener.stop(&mut app.state.server);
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
                                if let Some(listener) = app.mysql_listener.take() {
                                    listener.stop(&mut app.state.server);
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
                                    let ts = clock_ms();
                                    app.state.set_clock_ms(ts);
                                    if pr == Hit::BtnRunSql {
                                        app.run_sql_timed();
                                    } else {
                                        app.state.activate_hit(pr);
                                        app.state.sem_log.log_human(
                                            ts,
                                            NID_APP_CTL,
                                            "click",
                                            &format!("{pr:?}"),
                                            "ok",
                                        );
                                        app.sync_wal_if_dirty();
                                    }
                                    app.flush_effect();
                                    app.flush_sem_log(&mut client, &win);
                                }
                                dirty = true;
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            if p.wheel != 0 {
                                let ts = clock_ms();
                                app.state.set_clock_ms(ts);
                                app.state.scroll_grid(if p.wheel > 0 { -2 } else { 2 });
                                app.state.sem_log.log_human(
                                    ts,
                                    NODE_MAIN_SCROLL,
                                    "scroll",
                                    "Grid",
                                    if p.wheel > 0 { "wheel_up" } else { "wheel_down" },
                                );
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
            if app.mysql_listener.is_some() {
                let _ = client.wait_next(&[], 20_000_000);
            } else if client.wait_forever().is_err() {
                break;
            }
        }

        if let Some(listener) = app.mysql_listener.take() {
            listener.stop(&mut app.state.server);
        }
        let _ = client.destroy_window(win.wid);
        0
    }

    userlib::entry!(entry_main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    use std::fs;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use tabledb::cli::{run_cli, CliStorage};
    use tabledb::mysql_wire::{accept_mysql_conn, ConnPhase};
    use tabledb::session::DbServer;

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

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("serve") {
        let port: u16 = args
            .windows(2)
            .find(|w| w[0] == "--port")
            .and_then(|w| w[1].parse().ok())
            .unwrap_or(3306);
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind TCP port");
        let bound = listener.local_addr().unwrap().port();
        println!("LISTENING 127.0.0.1:{bound}");
        let _ = std::io::stdout().flush();
        let srv = Arc::new(Mutex::new(DbServer::starter()));
        let mut sid_sock = 1u32;
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let peer = stream
                .peer_addr()
                .map(|a| a.to_string())
                .unwrap_or_else(|_| String::from("127.0.0.1:0"));
            let srv_c = Arc::clone(&srv);
            let snum = sid_sock;
            sid_sock = sid_sock.wrapping_add(1);
            thread::spawn(move || {
                let mut conn = {
                    let mut g = srv_c.lock().unwrap();
                    match accept_mysql_conn(&mut g, snum, peer) {
                        Ok(c) => c,
                        Err(_) => return,
                    }
                };
                if stream.write_all(&conn.tx_buf).is_err() {
                    let mut g = srv_c.lock().unwrap();
                    g.close_session(conn.session_id);
                    return;
                }
                conn.tx_buf.clear();
                let mut buf = [0u8; 4096];
                while conn.phase != ConnPhase::Closed {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            {
                                let mut g = srv_c.lock().unwrap();
                                conn.feed_bytes(&buf[..n], &mut g);
                            }
                            if !conn.tx_buf.is_empty() {
                                if stream.write_all(&conn.tx_buf).is_err() {
                                    break;
                                }
                                conn.tx_buf.clear();
                            }
                        }
                    }
                }
                let mut g = srv_c.lock().unwrap();
                g.close_session(conn.session_id);
            });
        }
        return;
    }

    let out = run_cli(&args, &HostStorage);
    print!("{}", out.stdout);
    std::process::exit(out.exit_code);
}
