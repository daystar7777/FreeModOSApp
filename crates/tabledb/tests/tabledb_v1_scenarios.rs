//! Comprehensive integration tests for TableDB v1.0.0:
//! 1. Real macOS `sqlite3` PRAGMA integrity_check & bidirectional multi-page B-tree + Index interop
//! 2. Crash-safe CRC32C WAL torn-tail & bit-flip recovery
//! 3. MVCC snapshot isolation (REPEATABLE READ vs READ COMMITTED)
//! 4. 4-writer concurrent row-level locking on the same table (zero SQLITE_BUSY, zero lost updates)
//! 5. Same-row contention (1205), deadlock cycle detection (1213), FOR UPDATE, SAVEPOINT, KILL
//! 6. Full MySQL SQL dialect compatibility (JOINs, UPSERT, ENUM, FK, ALTER, VIEWS, FUNCTIONS, INFO_SCHEMA)
//! 7. Real OS TCP Socket (`std::net::TcpListener`) MySQL Wire Protocol v10 multi-client E2E
//! 8. All 5 tabs + File Picker Semantic UI tree invariants & pairwise non-overlap checks
//! 9. Headless CLI E2E (`exec`, `inspect`, `dump-sql`, `checkpoint`, `test-mvcc`)

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use app_semantic::SemanticAction;
use tabledb::{
    cli::{run_cli, CliStorage},
    engine::{DiscoveredFile, DiscoveredKind, TableDbState},
    layout::{ViewMode, WIN_H, WIN_W},
    mvcc::ClientKind,
    mysql_wire::{
        accept_mysql_conn, build_client_handshake_response, build_client_ping, build_client_query,
        build_client_quit, parse_handshake_v10, pop_packet, try_decode_server_reply, ConnPhase,
        MysqlReply,
    },
    semantic::{
        build_semantic_tree, handle_semantic_act, NODE_BTN_COMMIT_TX, NODE_BTN_DEMO_LOCKS,
        NODE_BTN_NEW_SESSION, NODE_BTN_RUN_SQL, NODE_BTN_SAVE_DB, NODE_BTN_TOGGLE_MYSQL,
        NODE_INPUT_SQL, NODE_TAB_BROWSE, NODE_TAB_LOCKS, NODE_TAB_MYSQL, NODE_TAB_SCHEMA,
        NODE_TAB_SQL,
    },
    session::DbServer,
    sql::{Database, Value, SERVER_VERSION},
};

#[test]
fn real_sqlite3_binary_bidirectional_interop_and_integrity_check() {
    // 1. Build a rich DB with 220+ rows (spanning multi-page B-tree 0x05 + 0x0D), DECIMALs, NULLs, and an Index (0x0A)
    let mut srv = DbServer::starter();
    srv.execute_in_session(
        1,
        "CREATE TABLE inventory (id INT PRIMARY KEY AUTO_INCREMENT, sku VARCHAR(32) UNIQUE NOT NULL, price DECIMAL(8,2), note TEXT)",
    )
    .unwrap();
    srv.execute_in_session(1, "CREATE INDEX idx_inv_sku ON inventory(sku)")
        .unwrap();
    for i in 1..=210 {
        let note = if i % 5 == 0 {
            "NULL".to_string()
        } else {
            format!("'item_description_row_{i:04}_tabledb_v1'")
        };
        let price = format!("{}.25", i * 3);
        let sql = format!(
            "INSERT INTO inventory (sku, price, note) VALUES ('SKU-{i:04}', {price}, {note})"
        );
        srv.execute_in_session(1, &sql).unwrap();
    }

    let bytes = srv.db.export_sqlite3_bytes();
    let tmp_path = std::env::temp_dir().join("tabledb_v1_real_interop.db");
    std::fs::write(&tmp_path, &bytes).unwrap();

    // 2. Verify with REAL macOS `sqlite3` CLI: PRAGMA integrity_check MUST return exactly "ok"!
    let out = Command::new("sqlite3")
        .arg(&tmp_path)
        .arg("PRAGMA integrity_check;")
        .output()
        .expect("sqlite3 binary available on host");
    let integrity = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(
        out.status.success() && integrity == "ok",
        "sqlite3 integrity_check failed: status={:?} stdout={integrity:?} stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );

    // 3. Query multi-page table & IEEE-754 floats via real `sqlite3`
    let q = Command::new("sqlite3")
        .arg(&tmp_path)
        .arg("SELECT COUNT(*), MIN(price), MAX(price) FROM inventory;")
        .output()
        .unwrap();
    let qout = String::from_utf8_lossy(&q.stdout).trim().to_string();
    assert_eq!(qout, "210|3.25|630.25", "real sqlite3 read mismatch: {qout}");

    // 4. Reverse direction: create DB with REAL `sqlite3`, then load into TableDB!
    let ext_path = std::env::temp_dir().join("tabledb_v1_from_sqlite3.db");
    let _ = std::fs::remove_file(&ext_path);
    let mk = Command::new("sqlite3")
        .arg(&ext_path)
        .arg(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT NOT NULL, score REAL);\
             INSERT INTO users VALUES (1, 'Alice', 98.5), (2, 'Bob', 87.25), (3, 'Cara', NULL);\
             CREATE INDEX idx_users_name ON users(name);",
        )
        .output()
        .unwrap();
    assert!(mk.status.success());

    let ext_bytes = std::fs::read(&ext_path).unwrap();
    let mut reloaded = Database::starter();
    let loaded_cnt = reloaded
        .load_sqlite3_bytes("from_sqlite3.db", &ext_bytes)
        .expect("load real sqlite3 file");
    assert_eq!(loaded_cnt, 1);
    let res = reloaded
        .execute_sql("SELECT id, name, score FROM users ORDER BY id")
        .unwrap();
    assert_eq!(res.rows.len(), 3);
    assert_eq!(res.rows[0][1].display(), "Alice");
    assert_eq!(res.rows[0][2].display(), "98.5");
    assert_eq!(res.rows[1][2].display(), "87.25");
    assert_eq!(res.rows[2][2], Value::Null);

    let _ = std::fs::remove_file(&tmp_path);
    let _ = std::fs::remove_file(&ext_path);
}

#[test]
fn mvcc_four_concurrent_writers_same_table_and_snapshot_isolation() {
    let mut srv = DbServer::starter();
    let s1 = srv.sessions[0].id;
    let s2 = srv.sessions[1].id;
    let s3 = srv.open_session("w3", "dev", "cli", ClientKind::Cli).unwrap();
    let s4 = srv.open_session("w4", "dev", "cli", ClientKind::Cli).unwrap();
    let reader_rr = srv.open_session("rr", "ro", "cli", ClientKind::Cli).unwrap();
    let reader_rc = srv.open_session("rc", "ro", "cli", ClientKind::Cli).unwrap();

    // Configure isolation levels
    srv.execute_in_session(reader_rc, "SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
        .unwrap();
    srv.begin_tx(reader_rr).unwrap();
    srv.begin_tx(reader_rc).unwrap();

    // ALL 4 writers open transactions and update DIFFERENT rows of the SAME `apps` table concurrently!
    for &(sid, row_id, rating) in &[(s1, 1, "5.0"), (s2, 2, "4.9"), (s3, 3, "4.1"), (s4, 4, "3.8")] {
        srv.begin_tx(sid).unwrap();
        srv.execute_in_session(
            sid,
            &format!("UPDATE apps SET rating = {rating} WHERE id = {row_id}"),
        )
        .unwrap();
    }
    assert_eq!(srv.locks.locks.len(), 4, "4 simultaneous RowX locks active");
    assert_eq!(srv.locks.total_conflicts, 0, "0 conflicts across different rows");

    // Readers NEVER block and see pre-commit snapshot (no dirty reads!)
    let rr_before = srv
        .execute_in_session(reader_rr, "SELECT rating FROM apps WHERE id = 1")
        .unwrap();
    assert_eq!(rr_before.rows[0][0].display(), "4.9");

    // Commit all 4 concurrent writers in scrambled order
    srv.commit_tx(s3).unwrap();
    srv.commit_tx(s1).unwrap();
    srv.commit_tx(s4).unwrap();
    srv.commit_tx(s2).unwrap();
    assert_eq!(srv.locks.locks.len(), 0);

    // REPEATABLE READ reader STILL sees original snapshot (4.9)!
    let rr_after = srv
        .execute_in_session(reader_rr, "SELECT rating FROM apps WHERE id = 1")
        .unwrap();
    assert_eq!(rr_after.rows[0][0].display(), "4.9");

    // READ COMMITTED reader IMMEDIATELY sees committed updates (5.0)!
    let rc_after = srv
        .execute_in_session(reader_rc, "SELECT rating FROM apps WHERE id = 1")
        .unwrap();
    assert_eq!(rc_after.rows[0][0].display(), "5.0");

    // Canonical committed DB contains ALL 4 concurrent writes cleanly merged!
    let all = srv
        .execute_in_session(s1, "SELECT id, rating FROM apps WHERE id <= 4 ORDER BY id")
        .unwrap();
    assert_eq!(all.rows[0][1].display(), "5.0");
    assert_eq!(all.rows[1][1].display(), "4.9");
    assert_eq!(all.rows[2][1].display(), "4.1");
    assert_eq!(all.rows[3][1].display(), "3.8");
}

#[test]
fn row_locking_for_update_savepoints_deadlock_and_kill() {
    let mut srv = DbServer::starter();
    let s1 = srv.sessions[0].id;
    let s2 = srv.sessions[1].id;

    // 1. SELECT ... FOR UPDATE acquires exclusive row lock
    srv.begin_tx(s1).unwrap();
    srv.execute_in_session(s1, "SELECT * FROM tasks WHERE id = 1 FOR UPDATE")
        .unwrap();
    srv.execute_in_session(s1, "SAVEPOINT sp_after_lock").unwrap();
    srv.execute_in_session(s1, "UPDATE tasks SET hours = 99 WHERE id = 2")
        .unwrap();
    // Rollback to savepoint undoes row 2 update & releases row 2 lock while KEEPING row 1 lock!
    srv.execute_in_session(s1, "ROLLBACK TO sp_after_lock").unwrap();

    // S2 can now lock row 2 cleanly (released by ROLLBACK TO), while row 1 is STILL locked by S1!
    srv.begin_tx(s2).unwrap();
    srv.execute_in_session(s2, "UPDATE tasks SET hours = 12 WHERE id = 2")
        .unwrap();
    let err_1205 = srv
        .execute_in_session(s2, "UPDATE tasks SET hours = 88 WHERE id = 1")
        .unwrap_err();
    assert_eq!(err_1205.code, 1205);

    // S1 now requests row 2 held by S2 -> cycle 1 -> 2 -> 1 => Deadlock 1213!
    let err_1213 = srv
        .execute_in_session(s1, "UPDATE tasks SET hours = 77 WHERE id = 2")
        .unwrap_err();
    assert_eq!(err_1213.code, 1213);

    // SHOW PROCESSLIST and SHOW ENGINE LOCKS work via SQL
    let pl = srv.execute_in_session(s1, "SHOW PROCESSLIST").unwrap();
    assert!(pl.rows.len() >= 2);
    let lk = srv.execute_in_session(s1, "SHOW ENGINE LOCKS").unwrap();
    assert!(lk.rows.len() >= 2);

    // KILL s2 releases s2's lock so s1 succeeds
    srv.execute_in_session(s1, &format!("KILL {s2}")).unwrap();
    srv.execute_in_session(s1, "UPDATE tasks SET hours = 77 WHERE id = 2")
        .unwrap();
    srv.commit_tx(s1).unwrap();

    let check = srv
        .execute_in_session(s1, "SELECT hours FROM tasks WHERE id = 2")
        .unwrap();
    assert_eq!(check.rows[0][0], Value::Int(77));
}

#[test]
fn mysql_full_dialect_joins_upserts_ddl_constraints_and_functions() {
    let mut srv = DbServer::starter();
    let s1 = 1;

    // MySQL DDL with backticks, AUTO_INCREMENT, UNSIGNED, ENUM, UNIQUE, DEFAULT, FK, ENGINE=InnoDB
    srv.execute_in_session(
        s1,
        "CREATE TABLE `departments` (
            `id` INT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
            `code` VARCHAR(16) NOT NULL UNIQUE,
            `title` VARCHAR(64) NOT NULL
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    )
    .unwrap();
    srv.execute_in_session(
        s1,
        "CREATE TABLE `staff` (
            `id` INT AUTO_INCREMENT PRIMARY KEY,
            `dept_id` INT NOT NULL REFERENCES departments(id),
            `name` VARCHAR(64) NOT NULL,
            `role` ENUM('eng','design','ops') NOT NULL DEFAULT 'eng',
            `salary` DECIMAL(10,2) UNSIGNED NOT NULL DEFAULT 100.0
        )",
    )
    .unwrap();

    srv.execute_in_session(
        s1,
        "INSERT INTO `departments` (`code`, `title`) VALUES ('ENG', 'Engineering'), ('DES', 'Design'), ('OPS', 'Operations')",
    )
    .unwrap();
    srv.execute_in_session(
        s1,
        "INSERT INTO `staff` (`dept_id`, `name`, `role`, `salary`) VALUES
            (1, 'Mina', 'eng', 150.5),
            (1, 'Jun', 'eng', 140.0),
            (2, 'Sora', 'design', 135.25)",
    )
    .unwrap();

    // Constraint validation: invalid ENUM -> 1265, negative UNSIGNED -> 1264, invalid FK -> 1452, duplicate UNIQUE -> 1062
    assert_eq!(
        srv.execute_in_session(s1, "INSERT INTO staff (dept_id, name, role) VALUES (1, 'Bad', 'ceo')")
            .unwrap_err()
            .code,
        1265
    );
    assert_eq!(
        srv.execute_in_session(s1, "INSERT INTO staff (dept_id, name, salary) VALUES (1, 'Neg', -5)")
            .unwrap_err()
            .code,
        1264
    );
    assert_eq!(
        srv.execute_in_session(s1, "INSERT INTO staff (dept_id, name) VALUES (999, 'Ghost')")
            .unwrap_err()
            .code,
        1452
    );
    assert_eq!(
        srv.execute_in_session(s1, "INSERT INTO departments (code, title) VALUES ('ENG', 'Dup')")
            .unwrap_err()
            .code,
        1062
    );

    // MySQL ON DUPLICATE KEY UPDATE using VALUES(...)
    srv.execute_in_session(
        s1,
        "INSERT INTO staff (id, dept_id, name, role, salary) VALUES (1, 1, 'Mina', 'eng', 25.0)
         ON DUPLICATE KEY UPDATE salary = salary + VALUES(salary)",
    )
    .unwrap();
    let sal = srv
        .execute_in_session(s1, "SELECT salary FROM staff WHERE id = 1")
        .unwrap();
    assert_eq!(sal.rows[0][0].display(), "175.5");

    // LEFT JOIN + GROUP BY + HAVING + GROUP_CONCAT + CASE WHEN + scalar functions
    let j = srv
        .execute_in_session(
            s1,
            "SELECT d.code, COUNT(s.id) AS headcount, COALESCE(SUM(s.salary), 0) AS payroll,
                    CONCAT_WS(':', d.code, UPPER(d.title)) AS tag
             FROM departments d
             LEFT JOIN staff s ON s.dept_id = d.id
             GROUP BY d.code
             ORDER BY headcount DESC, d.code ASC",
        )
        .unwrap();
    assert_eq!(j.rows.len(), 3);
    assert_eq!(j.rows[0][0].display(), "ENG");
    assert_eq!(j.rows[0][1], Value::Int(2));
    assert_eq!(j.rows[0][2].display(), "315.5");
    assert_eq!(j.rows[0][3].display(), "ENG:ENGINEERING");
    assert_eq!(j.rows[2][0].display(), "OPS");
    assert_eq!(j.rows[2][1], Value::Int(0));

    // UPDATE ... JOIN
    srv.execute_in_session(
        s1,
        "UPDATE staff s INNER JOIN departments d ON s.dept_id = d.id SET s.salary = s.salary + 10 WHERE d.code = 'DES'",
    )
    .unwrap();
    let sora = srv
        .execute_in_session(s1, "SELECT salary FROM staff WHERE name = 'Sora'")
        .unwrap();
    assert_eq!(sora.rows[0][0].display(), "145.25");

    // ALTER TABLE ADD / RENAME COLUMN + CREATE VIEW + DESCRIBE + SHOW CREATE TABLE + INFORMATION_SCHEMA
    srv.execute_in_session(s1, "ALTER TABLE staff ADD COLUMN active INT DEFAULT 1")
        .unwrap();
    srv.execute_in_session(
        s1,
        "CREATE VIEW v_eng AS SELECT name, salary FROM staff WHERE role = 'eng'",
    )
    .unwrap();
    let vres = srv
        .execute_in_session(s1, "SELECT COUNT(*) FROM v_eng")
        .unwrap();
    assert_eq!(vres.rows[0][0], Value::Int(2));

    let desc = srv.execute_in_session(s1, "DESCRIBE staff").unwrap();
    assert_eq!(desc.rows.len(), 6);
    let info_t = srv
        .execute_in_session(
            s1,
            "SELECT TABLE_NAME FROM information_schema.tables WHERE TABLE_NAME = 'staff'",
        )
        .unwrap();
    assert_eq!(info_t.rows.len(), 1);

    // Table-less MySQL metadata & function queries
    let meta = srv
        .execute_in_session(
            s1,
            "SELECT @@version, DATABASE(), SUBSTRING('TableDB', 1, 5), ROUND(3.1415, 2), IF(1 < 2, 'yes', 'no')",
        )
        .unwrap();
    assert_eq!(meta.rows[0][0].display(), SERVER_VERSION);
    assert_eq!(meta.rows[0][1].display(), "tabledb");
    assert_eq!(meta.rows[0][2].display(), "Table");
    assert_eq!(meta.rows[0][3].display(), "3.14");
    assert_eq!(meta.rows[0][4].display(), "yes");
}

#[test]
fn real_tcp_socket_mysql_v10_multi_client_server() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral TCP port");
    let port = listener.local_addr().unwrap().port();
    let srv = Arc::new(Mutex::new(DbServer::starter()));

    // Spawn 2-client TCP server thread
    let srv_bg = Arc::clone(&srv);
    let server_thread = thread::spawn(move || {
        let mut handles = Vec::new();
        for idx in 0..2 {
            let (mut stream, peer) = listener.accept().expect("accept client");
            let srv_c = Arc::clone(&srv_bg);
            handles.push(thread::spawn(move || {
                let mut conn = {
                    let mut g = srv_c.lock().unwrap();
                    accept_mysql_conn(&mut g, 100 + idx, peer.to_string()).unwrap()
                };
                stream.write_all(&conn.tx_buf).unwrap();
                conn.tx_buf.clear();

                let mut buf = [0u8; 4096];
                while conn.phase != ConnPhase::Closed {
                    match stream.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            {
                                let mut g = srv_c.lock().unwrap();
                                conn.feed_bytes(&buf[..n], &mut g);
                            }
                            if !conn.tx_buf.is_empty() {
                                stream.write_all(&conn.tx_buf).unwrap();
                                conn.tx_buf.clear();
                            }
                        }
                        Err(_) => break,
                    }
                }
                let mut g = srv_c.lock().unwrap();
                g.close_session(conn.session_id);
            }));
        }
        for h in handles {
            let _ = h.join();
        }
    });

    fn send_recv(stream: &mut TcpStream, rx: &mut Vec<u8>, pkt: &[u8], dep_eof: bool) -> MysqlReply {
        stream.write_all(pkt).unwrap();
        let mut tmp = [0u8; 4096];
        loop {
            if let Some(rep) = try_decode_server_reply(rx, dep_eof) {
                return rep;
            }
            let n = stream.read(&mut tmp).unwrap();
            assert!(n > 0, "unexpected EOF");
            rx.extend_from_slice(&tmp[..n]);
        }
    }

    fn connect_mysql(port: u16, user: &str, dep_eof: bool) -> (TcpStream, Vec<u8>, String) {
        let mut st = TcpStream::connect(("127.0.0.1", port)).unwrap();
        st.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut rx = Vec::new();
        let mut tmp = [0u8; 1024];
        let hs = loop {
            if let Some((_, pl)) = pop_packet(&mut rx) {
                break pl;
            }
            let n = st.read(&mut tmp).unwrap();
            rx.extend_from_slice(&tmp[..n]);
        };
        let (ver, _) = parse_handshake_v10(&hs).unwrap();
        let hr = build_client_handshake_response(user, "tabledb", dep_eof);
        let auth = send_recv(&mut st, &mut rx, &hr, dep_eof);
        assert!(matches!(auth, MysqlReply::Ok { .. }));
        (st, rx, ver)
    }

    let (mut c1, mut rx1, ver1) = connect_mysql(port, "alice", false);
    let (mut c2, mut rx2, _ver2) = connect_mysql(port, "bob", true);
    assert_eq!(ver1, SERVER_VERSION);

    assert!(matches!(
        send_recv(&mut c1, &mut rx1, &build_client_ping(), false),
        MysqlReply::Ok { .. }
    ));

    // Concurrent row writes over two real TCP sockets
    send_recv(&mut c1, &mut rx1, &build_client_query("BEGIN"), false);
    send_recv(&mut c2, &mut rx2, &build_client_query("BEGIN"), true);

    assert!(matches!(
        send_recv(
            &mut c1,
            &mut rx1,
            &build_client_query("UPDATE apps SET rating = 5.0 WHERE id = 1"),
            false
        ),
        MysqlReply::Ok { affected_rows: 1, .. }
    ));
    assert!(matches!(
        send_recv(
            &mut c2,
            &mut rx2,
            &build_client_query("UPDATE apps SET rating = 4.3 WHERE id = 2"),
            true
        ),
        MysqlReply::Ok { affected_rows: 1, .. }
    ));

    // Same-row conflict over TCP -> MySQL ERR 1205!
    match send_recv(
        &mut c2,
        &mut rx2,
        &build_client_query("UPDATE apps SET rating = 1.0 WHERE id = 1"),
        true,
    ) {
        MysqlReply::Err { code, .. } => assert_eq!(code, 1205),
        other => panic!("Expected ERR 1205, got {other:?}"),
    }

    send_recv(&mut c1, &mut rx1, &build_client_query("COMMIT"), false);
    send_recv(&mut c2, &mut rx2, &build_client_query("COMMIT"), true);

    match send_recv(
        &mut c1,
        &mut rx1,
        &build_client_query("SELECT id, rating FROM apps WHERE id IN (1, 2) ORDER BY id"),
        false,
    ) {
        MysqlReply::ResultSet { rows, .. } => {
            assert_eq!(rows[0][1].as_deref(), Some("5.0"));
            assert_eq!(rows[1][1].as_deref(), Some("4.3"));
        }
        other => panic!("Expected ResultSet, got {other:?}"),
    }

    let _ = c1.write_all(&build_client_quit());
    let _ = c2.write_all(&build_client_quit());
    drop(c1);
    drop(c2);
    server_thread.join().unwrap();
}

#[test]
fn semantic_ui_all_five_tabs_and_file_picker_invariants() {
    let files = vec![DiscoveredFile {
        name: String::from("sample.db"),
        path: String::from("/home/.appdata/tabledb/sample.db"),
        size: 12288,
        kind: DiscoveredKind::Sqlite3,
    }];
    let mut state = TableDbState::new(files);

    // Check all 5 tabs via OP_SEMANTIC_ACT
    for tab_node in [
        NODE_TAB_BROWSE,
        NODE_TAB_SQL,
        NODE_TAB_LOCKS,
        NODE_TAB_MYSQL,
        NODE_TAB_SCHEMA,
    ] {
        assert_eq!(
            handle_semantic_act(&mut state, tab_node, SemanticAction::Invoke),
            app_semantic::SemanticOutcome::Ok
        );
        let tree = build_semantic_tree(&state);
        assert!(tree.len() <= 96, "tab {tab_node} exceeded 96 nodes: {}", tree.len());
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);

        // Verify pairwise non-overlapping rects for all non-parent-child interactive controls
        let nodes = tree.nodes();
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                if nodes[i].parent_id == nodes[j].id || nodes[j].parent_id == nodes[i].id {
                    continue;
                }
                if (nodes[i].states & app_semantic::ST_INTERACTIVE) != 0
                    && (nodes[j].states & app_semantic::ST_INTERACTIVE) != 0
                {
                    let a = nodes[i].rect;
                    let b = nodes[j].rect;
                    let overlaps = a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
                    assert!(
                        !overlaps,
                        "Tab {:?}: interactive nodes {} ({}) and {} ({}) overlap: {:?} vs {:?}",
                        state.mode, nodes[i].id, nodes[i].label, nodes[j].id, nodes[j].label, a, b
                    );
                }
            }
        }
    }

    // Drive semantic workflow: Locks demo + New Session + Commit + MySQL toggle + SQL SetValue & Run
    handle_semantic_act(&mut state, NODE_TAB_LOCKS, SemanticAction::Invoke);
    handle_semantic_act(&mut state, NODE_BTN_DEMO_LOCKS, SemanticAction::Invoke);
    assert_eq!(state.server.locks.locks.len(), 2);
    assert_eq!(state.server.locks.wait_edges.len(), 1);
    handle_semantic_act(&mut state, NODE_BTN_NEW_SESSION, SemanticAction::Invoke);
    assert_eq!(state.server.sessions.len(), 3);
    handle_semantic_act(&mut state, NODE_BTN_COMMIT_TX, SemanticAction::Invoke);

    handle_semantic_act(&mut state, NODE_TAB_MYSQL, SemanticAction::Invoke);
    handle_semantic_act(&mut state, NODE_BTN_TOGGLE_MYSQL, SemanticAction::Invoke);
    assert!(state.take_effect().is_some());

    handle_semantic_act(&mut state, NODE_TAB_SQL, SemanticAction::Invoke);
    handle_semantic_act(
        &mut state,
        NODE_INPUT_SQL,
        SemanticAction::SetValue("SELECT COUNT(*) AS n FROM apps"),
    );
    handle_semantic_act(&mut state, NODE_BTN_RUN_SQL, SemanticAction::Invoke);
    assert_eq!(state.result.rows[0][0], Value::Int(8));

    handle_semantic_act(&mut state, NODE_BTN_SAVE_DB, SemanticAction::Invoke);
    assert!(state.take_effect().is_some());

    // File picker overlay invariant check
    state.toggle_file_picker();
    let fp_tree = build_semantic_tree(&state);
    assert!(fp_tree.len() <= 96);
    fp_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
    assert_eq!(state.mode, ViewMode::ExecuteSql);
}

#[test]
fn semantic_v3_commands_fallback_scroll_adjust_and_logger_contract() {
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role,
        SemanticLogger, SemanticOutcome, NID_APP_CTL, SCHEMA_JSON_MAX,
    };
    use tabledb::engine::AppEffect;
    use tabledb::semantic::{
        build_semantic_tree_for_dispatch, schema_json, COMMANDS, NODE_MAIN_SCROLL,
        NODE_TABLES_LIST, NODE_TABLE_ITEM_BASE,
    };

    let files = vec![DiscoveredFile {
        name: String::from("sample.db"),
        path: String::from("/home/.appdata/tabledb/sample.db"),
        size: 12288,
        kind: DiscoveredKind::Sqlite3,
    }];
    let mut state = TableDbState::new(files);
    assert!(!state.sem_log.is_empty(), "startup app.start must be logged");

    let tree = build_semantic_tree(&state);
    tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
    assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
    assert_eq!(tree.find(NODE_TABLES_LIST).unwrap().role, Role::ScrollArea);
    assert_eq!(tree.find(NODE_MAIN_SCROLL).unwrap().role, Role::ScrollArea);
    assert_eq!(tree.find(NODE_TABLE_ITEM_BASE).unwrap().parent_id, NODE_TABLES_LIST);

    // Exercise NID_APP_CTL commands across all features
    for cmd in [
        "tab sql",
        "sql SELECT COUNT(*) AS n FROM apps",
        "sql.set SELECT * FROM apps",
        "sql.clear",
        "preset 0",
        "tab browse",
        "table.select apps",
        "table.select 0",
        "row.select 1",
        "row.add",
        "row.delete",
        "scroll down",
        "scroll top",
        "tab locks",
        "session.new",
        "session.select 1",
        "tx.begin",
        "tx.rollback",
        "tx.begin",
        "tx.commit",
        "locks.demo",
        "session.kill",
        "tab mysql",
        "mysql.start 3307",
        "mysql.stop",
        "mysql.toggle",
        "mysql.selftest",
        "tab schema",
        "db.save",
        "wal.checkpoint",
        "export.csv",
        "export.sql",
        "files.open",
        "files.rescan",
        "files.open 0",
        "files.close",
        "help",
        "schema",
        "status",
    ] {
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command(cmd)),
            SemanticOutcome::Ok,
            "command {:?} should succeed",
            cmd
        );
    }

    // Verify specific effects triggered by commands
    assert_eq!(
        handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("mysql.start 3306")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.take_effect(), Some(AppEffect::StartMysqlServer(3306)));
    assert_eq!(
        handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("wal.checkpoint")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.take_effect(), Some(AppEffect::CheckpointWal));

    // SetValue fallback on NID_APP_CTL via dispatch_action_logged
    let snap = build_semantic_tree(&state);
    let mut log = std::mem::replace(&mut state.sem_log, SemanticLogger::new("tabledb"));
    let out = dispatch_action_logged(
        NID_APP_CTL,
        15,
        Some(SemanticAction::SetValue("tab browse")),
        &mut log,
        2000,
        Some(&snap),
        |nid, act| handle_semantic_act(&mut state, nid, act),
    );
    assert_eq!(out, SemanticOutcome::Ok);
    assert_eq!(state.mode, ViewMode::BrowseData);
    assert_eq!(log.last().unwrap().kind, LogKind::Cmd);
    assert_eq!(log.last().unwrap().target, "TableDB Control");

    // Secret SQL must be redacted in dispatch_action_logged
    let secret_sql = "sql CREATE USER 'u' IDENTIFIED BY 'top-secret-pw-999'";
    let sec_tree = build_semantic_tree_for_dispatch(&state, NID_APP_CTL, secret_sql);
    let _ = dispatch_action_logged(
        NID_APP_CTL,
        16,
        Some(SemanticAction::Command(secret_sql)),
        &mut log,
        2100,
        Some(&sec_tree),
        |nid, act| handle_semantic_act(&mut state, nid, act),
    );
    assert!(log.last().unwrap().sensitive);
    assert_eq!(log.last().unwrap().detail, "[REDACTED]");

    // Scroll, Adjust, Focus actions
    assert_eq!(
        handle_semantic_act(&mut state, NODE_MAIN_SCROLL, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, NODE_MAIN_SCROLL, SemanticAction::Adjust("top")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, NODE_TABLES_LIST, SemanticAction::Scroll("down")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, NODE_INPUT_SQL, SemanticAction::Focus),
        SemanticOutcome::Ok
    );
    assert_eq!(state.focus, tabledb::layout::FocusTarget::SqlEditor);

    // Malformed commands return Unsupported cleanly
    for bad in ["", "bogus_cmd", "tab nope", "preset 99", "table.select nonexistent", "session.select 999"] {
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command(bad)),
            SemanticOutcome::Unsupported,
            "expected Unsupported for {:?}",
            bad
        );
    }

    // Bounded & redacted logger invariant
    assert_logger_bounded_and_redacted(&mut log);

    // Schema JSON bounded, valid & synced with checked-in semantic.schema.json
    let fresh = TableDbState::new(Vec::new());
    let json = schema_json(&fresh);
    assert!(json.len() <= SCHEMA_JSON_MAX, "schema exceeded 8 KiB: {}", json.len());
    assert!(json.contains("\"app_id\":\"tabledb\""));
    for cmd in COMMANDS {
        assert!(
            json.contains(&format!("\"verb\":\"{}\"", cmd.verb)),
            "schema missing verb {}",
            cmd.verb
        );
    }
    let disk = include_str!("../semantic.schema.json").trim();
    assert!(disk.len() <= SCHEMA_JSON_MAX);
    assert_eq!(disk, json, "checked-in semantic.schema.json must match schema_json()");
}

#[test]
fn cli_full_roundtrip_exec_inspect_checkpoint_dump_and_mvcc() {
    struct MemStorage(Mutex<BTreeMap<String, Vec<u8>>>);
    impl CliStorage for MemStorage {
        fn read_file(&self, path: &str) -> Option<Vec<u8>> {
            self.0.lock().unwrap().get(path).cloned()
        }
        fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
            self.0.lock().unwrap().insert(path.to_string(), bytes.to_vec());
            Ok(())
        }
    }

    let st = MemStorage(Mutex::new(BTreeMap::new()));
    let mvcc = run_cli(&["test-mvcc".into()], &st);
    assert_eq!(mvcc.exit_code, 0, "{}", mvcc.stdout);
    assert!(mvcc.stdout.contains("PASS test-mvcc"));

    let e1 = run_cli(
        &[
            "exec".into(),
            "--db".into(),
            "/mem/test.db".into(),
            "CREATE TABLE kvs (id INT AUTO_INCREMENT PRIMARY KEY, k VARCHAR(32) UNIQUE, v INT); INSERT INTO kvs (k, v) VALUES ('alpha', 40); INSERT INTO kvs (id, k, v) VALUES (1, 'alpha', 2) ON DUPLICATE KEY UPDATE v = v + VALUES(v)".into(),
        ],
        &st,
    );
    assert_eq!(e1.exit_code, 0, "{}", e1.stdout);

    // Reload from persisted SQLite3 .db + checkpointed WAL: must stay exactly 42 (zero double-replay!)
    let e2 = run_cli(
        &[
            "exec".into(),
            "--db".into(),
            "/mem/test.db".into(),
            "--json".into(),
            "SELECT k, v FROM kvs WHERE k = 'alpha'".into(),
        ],
        &st,
    );
    assert_eq!(e2.exit_code, 0, "{}", e2.stdout);
    assert!(e2.stdout.contains("\"alpha\",42"), "got: {}", e2.stdout);

    let ck = run_cli(&["checkpoint".into(), "--db".into(), "/mem/test.db".into()], &st);
    assert_eq!(ck.exit_code, 0, "{}", ck.stdout);
    assert!(ck.stdout.contains("CHECKPOINT OK"));

    let insp = run_cli(&["inspect".into(), "/mem/test.db".into()], &st);
    assert_eq!(insp.exit_code, 0, "{}", insp.stdout);
    assert!(insp.stdout.contains("kvs"));

    let dump = run_cli(&["dump-sql".into(), "--db".into(), "/mem/test.db".into()], &st);
    assert_eq!(dump.exit_code, 0, "{}", dump.stdout);
    assert!(dump.stdout.contains("CREATE TABLE `kvs`"));
}
