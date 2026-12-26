//! Multi-Connection MVCC Database Server (`DbServer`) for TableDB v1.0.0.
//!
//! Coordinates up to 16 concurrent sessions (`GUI`, `CLI`, `TCP MySQL:3306`, `AgentBus`) over
//! a single canonical committed `Database` + `LockManager` + CRC32C `WalState`:
//! - Readers NEVER block writers (MVCC snapshot isolation).
//! - Concurrent writers modifying different rows of the same table execute in parallel and merge
//!   atomically via `RowDelta` on `COMMIT` with zero `SQLITE_BUSY` or lost updates.
//! - Same-row contention enforces row-level locks (`1205`) and DFS wait-for cycle detection (`1213`).
//! - Uncommitted transactions roll back automatically on `ROLLBACK`, `KILL`, or client disconnect.

#![deny(clippy::float_arithmetic)]

use crate::{
    mvcc::{ClientKind, IsolationLevel, LockManager, LockMode, LockScope, MAX_SESSIONS},
    sql::{Database, ExecContext, QueryResult, RowDelta, SqlError, Value},
    sql_parser::{parse_statement, split_sql_statements, SqlStmt},
    wal::{recover_wal, WalRecovery, WalState},
};
use alloc::{format, string::String, vec, vec::Vec};

#[derive(Debug, Clone)]
pub struct SavepointSnapshot {
    pub name: String,
    pub working_db: Database,
    pub deltas_len: usize,
    pub wal_stmts_len: usize,
    pub last_lock_id: u64,
}

#[derive(Debug, Clone)]
pub struct ActiveTx {
    pub tx_id: u64,
    pub snapshot_ver: u64,
    pub working_db: Database,
    pub deltas: Vec<RowDelta>,
    pub wal_stmts: Vec<String>,
    pub savepoints: Vec<SavepointSnapshot>,
}

#[derive(Debug, Clone)]
pub struct DbSession {
    pub id: u32,
    pub name: String,
    pub user: String,
    pub host: String,
    pub db_name: String,
    pub client_kind: ClientKind,
    pub autocommit: bool,
    pub isolation: IsolationLevel,
    pub foreign_keys: bool,
    pub tx: Option<ActiveTx>,
    pub last_insert_id: i64,
    pub last_row_count: i64,
    pub queries_run: u64,
    pub last_sql: String,
}

impl DbSession {
    pub fn in_tx(&self) -> bool {
        self.tx.is_some()
    }

    pub fn tx_id(&self) -> u64 {
        self.tx.as_ref().map(|t| t.tx_id).unwrap_or(0)
    }

    pub fn status_badge(&self) -> &'static str {
        if self.tx.is_some() {
            "IN TX"
        } else if self.autocommit {
            "AUTO"
        } else {
            "MANUAL"
        }
    }
}

/// Canonical Multi-Connection MVCC Engine coordinating committed `Database`, `LockManager`,
/// `WalState`, and live `DbSession`s.
#[derive(Debug, Clone)]
pub struct DbServer {
    pub db: Database,
    pub locks: LockManager,
    pub wal: WalState,
    pub sessions: Vec<DbSession>,
    pub next_session_id: u32,
    pub next_tx_id: u64,
    pub commit_version: u64,
    pub total_queries: u64,
    pub total_commits: u64,
    pub total_rollbacks: u64,
    pub dirty_for_sqlite_flush: bool,
}

impl DbServer {
    pub fn new(db: Database) -> Self {
        let mut srv = Self {
            db,
            locks: LockManager::new(),
            wal: WalState::new(),
            sessions: Vec::new(),
            next_session_id: 1,
            next_tx_id: 1,
            commit_version: 1,
            total_queries: 0,
            total_commits: 0,
            total_rollbacks: 0,
            dirty_for_sqlite_flush: false,
        };
        // Always start with primary GUI/Studio session #1 and secondary session #2 ready
        let _ = srv.open_session("conn-1", "root", "local-gui", ClientKind::Gui);
        let _ = srv.open_session("conn-2", "analyst", "local-gui", ClientKind::Gui);
        srv
    }

    pub fn starter() -> Self {
        Self::new(Database::starter())
    }

    pub fn open_session(
        &mut self,
        name: &str,
        user: &str,
        host: &str,
        client_kind: ClientKind,
    ) -> Result<u32, SqlError> {
        if self.sessions.len() >= MAX_SESSIONS {
            return Err(SqlError::new(
                1040,
                "08004",
                format!("Too many connections (max {MAX_SESSIONS})"),
            ));
        }
        let id = self.next_session_id;
        self.next_session_id = self.next_session_id.saturating_add(1);
        self.sessions.push(DbSession {
            id,
            name: String::from(name),
            user: String::from(user),
            host: String::from(host),
            db_name: self.db.current_db_name.clone(),
            client_kind,
            autocommit: true,
            isolation: IsolationLevel::RepeatableRead,
            foreign_keys: true,
            tx: None,
            last_insert_id: 0,
            last_row_count: 0,
            queries_run: 0,
            last_sql: String::new(),
        });
        Ok(id)
    }

    pub fn close_session(&mut self, session_id: u32) -> bool {
        if let Some(pos) = self.sessions.iter().position(|s| s.id == session_id) {
            if self.sessions[pos].tx.is_some() {
                self.total_rollbacks += 1;
            }
            self.locks.release_tx_locks(session_id, true);
            self.sessions.remove(pos);
            true
        } else {
            false
        }
    }

    pub fn session(&self, session_id: u32) -> Option<&DbSession> {
        self.sessions.iter().find(|s| s.id == session_id)
    }

    pub fn session_mut(&mut self, session_id: u32) -> Option<&mut DbSession> {
        self.sessions.iter_mut().find(|s| s.id == session_id)
    }

    /// Return the visible database view for `session_id` (working tx snapshot or committed DB).
    pub fn visible_db(&self, session_id: u32) -> &Database {
        if let Some(s) = self.session(session_id) {
            if let Some(ref tx) = s.tx {
                return &tx.working_db;
            }
        }
        &self.db
    }

    /// Replay a raw CRC32C WAL buffer on top of `self.db` (crash recovery).
    pub fn recover_from_wal_bytes(&mut self, bytes: &[u8]) -> Result<WalRecovery, String> {
        let rec = recover_wal(bytes).map_err(String::from)?;
        let mut replayed = 0u32;
        let mut ctx = ExecContext::default();
        for frame in &rec.frames {
            for stmt in &frame.statements {
                if let Ok(out) = self.db.execute_single_with_ctx(stmt, &mut ctx) {
                    let _ = out;
                }
            }
            replayed += 1;
        }
        self.wal.last_recovery_replayed = replayed;
        self.wal.last_recovery_discarded = rec.discarded_tail_bytes;
        if rec.valid_bytes >= 8 {
            self.wal.buffer = bytes[..rec.valid_bytes].to_vec();
            self.wal.frames_since_checkpoint = rec.frames.len() as u32;
            self.wal.total_wal_bytes = self.wal.buffer.len();
            self.wal.next_seq = rec
                .frames
                .last()
                .map(|f| f.seq.saturating_add(1))
                .unwrap_or(1);
        }
        Ok(rec)
    }

    /// Execute one or more `;`-separated SQL statements in `session_id`.
    pub fn execute_in_session(
        &mut self,
        session_id: u32,
        raw_sql: &str,
    ) -> Result<QueryResult, SqlError> {
        if self.session(session_id).is_none() {
            return Err(SqlError::new(
                1094,
                "HY000",
                format!("Unknown session id: {session_id}"),
            ));
        }
        let stmts = split_sql_statements(raw_sql);
        if stmts.is_empty() {
            return Err(SqlError::syntax("Query is empty"));
        }
        let mut last: Option<QueryResult> = None;
        for stmt_sql in stmts {
            let res = self.execute_single_in_session(session_id, &stmt_sql)?;
            last = Some(res);
        }
        last.ok_or_else(|| SqlError::syntax("Query is empty"))
    }

    fn execute_single_in_session(
        &mut self,
        session_id: u32,
        stmt_sql: &str,
    ) -> Result<QueryResult, SqlError> {
        let trimmed = stmt_sql.trim().trim_end_matches(';').trim();
        if trimmed.is_empty() {
            return Err(SqlError::syntax("Query is empty"));
        }
        self.total_queries = self.total_queries.saturating_add(1);
        if let Some(s) = self.session_mut(session_id) {
            s.queries_run = s.queries_run.saturating_add(1);
            s.last_sql = String::from(trimmed);
        }

        // Dot commands delegate cleanly to the session's visible DB
        if trimmed.starts_with('.') {
            let mut ctx = self.make_ctx(session_id);
            let mut view = self.visible_db(session_id).clone();
            let out = view.execute_single_with_ctx(trimmed, &mut ctx)?;
            return Ok(out.result);
        }

        let parsed = parse_statement(trimmed)?;
        match parsed {
            SqlStmt::Begin(_) => self.begin_tx(session_id),
            SqlStmt::Commit => self.commit_tx(session_id),
            SqlStmt::Rollback => self.rollback_tx(session_id),
            SqlStmt::Savepoint(name) => self.create_savepoint(session_id, &name),
            SqlStmt::RollbackTo(name) => self.rollback_to_savepoint(session_id, &name),
            SqlStmt::ReleaseSavepoint(name) => self.release_savepoint(session_id, &name),
            SqlStmt::LockTables(specs) => self.lock_tables(session_id, &specs),
            SqlStmt::UnlockTables => {
                self.locks.release_tx_locks(session_id, true);
                Ok(self.ok_msg("Tables unlocked", session_id))
            }
            SqlStmt::SetVar { name, value } => self.set_session_var(session_id, &name, &value),
            SqlStmt::SetIsolation(lvl) => self.set_isolation(session_id, &lvl),
            SqlStmt::UseDb(db_name) => {
                if let Some(s) = self.session_mut(session_id) {
                    s.db_name = db_name.clone();
                }
                self.db.current_db_name = db_name.clone();
                Ok(self.ok_msg(&format!("Database changed to '{db_name}'"), session_id))
            }
            SqlStmt::ShowProcesslist => Ok(self.exec_show_processlist()),
            SqlStmt::ShowEngineLocks => Ok(self.exec_show_engine_locks()),
            SqlStmt::KillSession(target_id) => self.kill_session(session_id, target_id),
            SqlStmt::Pragma {
                ref name,
                ref arg,
                ref value,
            } if name == "wal_checkpoint" || name == "tabledb_locks" => {
                if name == "tabledb_locks" {
                    return Ok(self.exec_show_engine_locks());
                }
                let frames = self.wal.frames_since_checkpoint;
                self.wal.mark_checkpointed();
                let _ = (arg, value);
                Ok(QueryResult {
                    columns: vec![
                        String::from("busy"),
                        String::from("log"),
                        String::from("checkpointed"),
                    ],
                    rows: vec![vec![
                        Value::Int(0),
                        Value::Int(frames as i64),
                        Value::Int(frames as i64),
                    ]],
                    affected_rows: 1,
                    affected_table: None,
                    last_insert_id: 0,
                    message: format!("WAL checkpointed ({frames} frames flushed)"),
                    is_mutation: false,
                    elapsed_us: 0,
                })
            }
            SqlStmt::Select(ref sel)
                if sel
                    .from
                    .as_ref()
                    .map(|f| f.name.eq_ignore_ascii_case("information_schema.innodb_locks"))
                    .unwrap_or(false) =>
            {
                Ok(self.exec_show_engine_locks())
            }
            other => self.execute_data_stmt(session_id, trimmed, &other),
        }
    }

    pub fn begin_tx(&mut self, session_id: u32) -> Result<QueryResult, SqlError> {
        let already = self.session(session_id).map(|s| s.tx.is_some()).unwrap_or(false);
        if already {
            // Implicit commit of existing tx per MySQL semantics
            let _ = self.commit_tx(session_id)?;
        }
        let tx_id = self.next_tx_id;
        self.next_tx_id = self.next_tx_id.saturating_add(1);
        let snap_ver = self.commit_version;
        let working_db = self.db.clone();
        if let Some(s) = self.session_mut(session_id) {
            s.tx = Some(ActiveTx {
                tx_id,
                snapshot_ver: snap_ver,
                working_db,
                deltas: Vec::new(),
                wal_stmts: Vec::new(),
                savepoints: Vec::new(),
            });
        }
        Ok(self.ok_msg(
            &format!("Started TX #{tx_id} (MVCC snapshot v{snap_ver})"),
            session_id,
        ))
    }

    pub fn commit_tx(&mut self, session_id: u32) -> Result<QueryResult, SqlError> {
        let tx_opt = self.session_mut(session_id).and_then(|s| s.tx.take());
        let Some(tx) = tx_opt else {
            self.locks.release_tx_locks(session_id, false);
            return Ok(self.ok_msg("COMMIT (no active transaction)", session_id));
        };

        // Atomically apply every logical RowDelta onto the canonical committed Database!
        // Because row locks prevented conflicting edits to the same row, concurrent writers on
        // different rows merge cleanly without overwriting one another!
        let delta_count = tx.deltas.len();
        for d in &tx.deltas {
            self.db.apply_delta(d);
        }
        if !tx.wal_stmts.is_empty() {
            let _ = self.wal.append_commit(tx.tx_id, &tx.wal_stmts);
            self.dirty_for_sqlite_flush = true;
        }
        if delta_count > 0 {
            self.commit_version = self.commit_version.saturating_add(1);
        }
        self.total_commits = self.total_commits.saturating_add(1);
        self.locks.release_tx_locks(session_id, false);

        Ok(self.ok_msg(
            &format!(
                "Committed TX #{} ({delta_count} delta(s), MVCC v{})",
                tx.tx_id, self.commit_version
            ),
            session_id,
        ))
    }

    pub fn rollback_tx(&mut self, session_id: u32) -> Result<QueryResult, SqlError> {
        let tx_opt = self.session_mut(session_id).and_then(|s| s.tx.take());
        self.locks.release_tx_locks(session_id, false);
        if let Some(tx) = tx_opt {
            self.total_rollbacks = self.total_rollbacks.saturating_add(1);
            Ok(self.ok_msg(
                &format!(
                    "Rolled back TX #{} ({} delta(s) discarded)",
                    tx.tx_id,
                    tx.deltas.len()
                ),
                session_id,
            ))
        } else {
            Ok(self.ok_msg("ROLLBACK (no active transaction)", session_id))
        }
    }

    fn create_savepoint(&mut self, session_id: u32, name: &str) -> Result<QueryResult, SqlError> {
        let last_lid = self.locks.last_lock_id_for(session_id);
        let Some(s) = self.session_mut(session_id) else {
            return Err(SqlError::new(1094, "HY000", "Unknown session"));
        };
        let Some(ref mut tx) = s.tx else {
            return Err(SqlError::new(
                1305,
                "42000",
                "SAVEPOINT requires an active transaction (run BEGIN first)",
            ));
        };
        tx.savepoints.retain(|sp| !sp.name.eq_ignore_ascii_case(name));
        tx.savepoints.push(SavepointSnapshot {
            name: String::from(name),
            working_db: tx.working_db.clone(),
            deltas_len: tx.deltas.len(),
            wal_stmts_len: tx.wal_stmts.len(),
            last_lock_id: last_lid,
        });
        Ok(self.ok_msg(&format!("Created SAVEPOINT {name}"), session_id))
    }

    fn rollback_to_savepoint(
        &mut self,
        session_id: u32,
        name: &str,
    ) -> Result<QueryResult, SqlError> {
        let mut release_after_id = None;
        if let Some(s) = self.session_mut(session_id) {
            if let Some(ref mut tx) = s.tx {
                if let Some(pos) = tx
                    .savepoints
                    .iter()
                    .position(|sp| sp.name.eq_ignore_ascii_case(name))
                {
                    let sp = tx.savepoints[pos].clone();
                    tx.working_db = sp.working_db;
                    tx.deltas.truncate(sp.deltas_len);
                    tx.wal_stmts.truncate(sp.wal_stmts_len);
                    tx.savepoints.truncate(pos + 1);
                    release_after_id = Some(sp.last_lock_id);
                }
            }
        }
        if let Some(lid) = release_after_id {
            self.locks.release_locks_after(session_id, lid);
            Ok(self.ok_msg(&format!("Rolled back to SAVEPOINT {name}"), session_id))
        } else {
            Err(SqlError::new(
                1305,
                "42000",
                format!("SAVEPOINT {name} does not exist"),
            ))
        }
    }

    fn release_savepoint(
        &mut self,
        session_id: u32,
        name: &str,
    ) -> Result<QueryResult, SqlError> {
        if let Some(s) = self.session_mut(session_id) {
            if let Some(ref mut tx) = s.tx {
                if let Some(pos) = tx
                    .savepoints
                    .iter()
                    .position(|sp| sp.name.eq_ignore_ascii_case(name))
                {
                    tx.savepoints.truncate(pos);
                    return Ok(self.ok_msg(&format!("Released SAVEPOINT {name}"), session_id));
                }
            }
        }
        Err(SqlError::new(
            1305,
            "42000",
            format!("SAVEPOINT {name} does not exist"),
        ))
    }

    fn lock_tables(
        &mut self,
        session_id: u32,
        specs: &[(String, LockMode)],
    ) -> Result<QueryResult, SqlError> {
        let tx_id = self.session(session_id).map(DbSession::tx_id).unwrap_or(0);
        for (tbl, mode) in specs {
            if self.db.find_table(tbl).is_none() {
                return Err(SqlError::no_table(tbl));
            }
            if let Err(lerr) = self.locks.acquire(
                session_id,
                tx_id,
                LockScope::Table(tbl.to_ascii_lowercase()),
                *mode,
                true,
            ) {
                return Err(SqlError::new(
                    lerr.mysql_code(),
                    lerr.sql_state(),
                    lerr.message(),
                ));
            }
        }
        Ok(self.ok_msg(&format!("Locked {} table(s)", specs.len()), session_id))
    }

    fn set_session_var(
        &mut self,
        session_id: u32,
        name: &str,
        value: &str,
    ) -> Result<QueryResult, SqlError> {
        if name == "autocommit" {
            let on = value == "1"
                || value.eq_ignore_ascii_case("on")
                || value.eq_ignore_ascii_case("true");
            if let Some(s) = self.session_mut(session_id) {
                s.autocommit = on;
            }
            return Ok(self.ok_msg(
                &format!("SET autocommit = {}", if on { "ON" } else { "OFF" }),
                session_id,
            ));
        }
        if name == "foreign_key_checks" {
            let on = value != "0" && !value.eq_ignore_ascii_case("off");
            if let Some(s) = self.session_mut(session_id) {
                s.foreign_keys = on;
            }
            return Ok(self.ok_msg(
                &format!("SET foreign_key_checks = {}", if on { 1 } else { 0 }),
                session_id,
            ));
        }
        Ok(self.ok_msg(&format!("SET {name} = {value}"), session_id))
    }

    fn set_isolation(&mut self, session_id: u32, raw: &str) -> Result<QueryResult, SqlError> {
        let up = raw.to_ascii_uppercase();
        let lvl = if up.contains("COMMITTED") {
            IsolationLevel::ReadCommitted
        } else if up.contains("SERIALIZABLE") {
            IsolationLevel::Serializable
        } else {
            IsolationLevel::RepeatableRead
        };
        if let Some(s) = self.session_mut(session_id) {
            s.isolation = lvl;
        }
        Ok(self.ok_msg(
            &format!("Isolation level set to {}", lvl.label()),
            session_id,
        ))
    }

    fn kill_session(&mut self, caller_id: u32, target_id: u32) -> Result<QueryResult, SqlError> {
        if target_id == caller_id {
            // Rollback caller's tx and release locks without removing caller itself
            return self.rollback_tx(caller_id);
        }
        if self.session(target_id).is_none() {
            return Err(SqlError::new(
                1094,
                "HY000",
                format!("Unknown thread/session id: {target_id}"),
            ));
        }
        // Rollback target's transaction & release locks; close if non-primary
        let _ = self.rollback_tx(target_id);
        self.locks.release_tx_locks(target_id, true);
        if target_id > 1 {
            self.close_session(target_id);
        }
        Ok(self.ok_msg(&format!("Killed session #{target_id} and released locks"), caller_id))
    }

    /// Execute a DML / DDL / SELECT statement inside `session_id` with MVCC snapshot + Row Locking.
    fn execute_data_stmt(
        &mut self,
        session_id: u32,
        stmt_sql: &str,
        stmt: &SqlStmt,
    ) -> Result<QueryResult, SqlError> {
        let is_write_stmt = matches!(
            stmt,
            SqlStmt::CreateTable { .. }
                | SqlStmt::DropTable { .. }
                | SqlStmt::TruncateTable(_)
                | SqlStmt::AlterTable { .. }
                | SqlStmt::CreateIndex { .. }
                | SqlStmt::DropIndex { .. }
                | SqlStmt::CreateView { .. }
                | SqlStmt::DropView { .. }
                | SqlStmt::Insert { .. }
                | SqlStmt::Update { .. }
                | SqlStmt::Delete { .. }
        );

        let (autocommit, isolation, has_tx) = {
            let s = self
                .session(session_id)
                .ok_or_else(|| SqlError::new(1094, "HY000", "Unknown session"))?;
            (s.autocommit, s.isolation, s.tx.is_some())
        };

        // If autocommit is OFF and no tx is active yet, start a transaction implicitly per MySQL
        if !autocommit && !has_tx && is_write_stmt {
            let _ = self.begin_tx(session_id)?;
        }

        // For READ COMMITTED inside an active tx, refresh working view from latest committed DB + own deltas
        let in_tx = self.session(session_id).map(|s| s.tx.is_some()).unwrap_or(false);
        if in_tx && isolation == IsolationLevel::ReadCommitted {
            let own_deltas = self
                .session(session_id)
                .and_then(|s| s.tx.as_ref())
                .map(|t| t.deltas.clone())
                .unwrap_or_default();
            let mut refreshed = self.db.clone();
            for d in &own_deltas {
                refreshed.apply_delta(d);
            }
            let cv = self.commit_version;
            if let Some(s) = self.session_mut(session_id) {
                if let Some(ref mut tx) = s.tx {
                    tx.working_db = refreshed;
                    tx.snapshot_ver = cv;
                }
            }
        }

        // Stage execution on a cloned candidate view so lock failures leave session state 100% clean!
        let mut ctx = self.make_ctx(session_id);
        let mut staged_db = self.visible_db(session_id).clone();
        let out = staged_db.execute_parsed(stmt, &mut ctx)?;

        // Acquire every required row/table lock BEFORE mutating session or canonical DB!
        let tx_id = if in_tx {
            self.session(session_id).map(DbSession::tx_id).unwrap_or(0)
        } else {
            let tmp = self.next_tx_id;
            self.next_tx_id = self.next_tx_id.saturating_add(1);
            tmp
        };

        let mut acquired_in_this_stmt = Vec::new();
        for req in &out.locks_needed {
            let scope = match &req.row_key {
                Some(rk) => LockScope::Row(req.table.clone(), rk.clone()),
                None => LockScope::Table(req.table.clone()),
            };
            match self.locks.acquire(session_id, tx_id, scope, req.mode, false) {
                Ok(lid) => acquired_in_this_stmt.push(lid),
                Err(lerr) => {
                    // Release only partial locks acquired during this failed statement
                    if !in_tx {
                        self.locks.release_tx_locks(session_id, false);
                    }
                    return Err(SqlError::new(
                        lerr.mysql_code(),
                        lerr.sql_state(),
                        lerr.message(),
                    ));
                }
            }
        }

        // Persist session context updates
        if let Some(s) = self.session_mut(session_id) {
            s.last_insert_id = ctx.last_insert_id;
            s.last_row_count = ctx.last_row_count;
            s.foreign_keys = ctx.foreign_keys;
        }

        if in_tx {
            // Store staged view & append RowDeltas into the active transaction (committed on COMMIT)
            if let Some(s) = self.session_mut(session_id) {
                if let Some(ref mut tx) = s.tx {
                    tx.working_db = staged_db;
                    if !out.deltas.is_empty() {
                        tx.deltas.extend(out.deltas);
                        tx.wal_stmts.push(String::from(stmt_sql));
                    }
                }
            }
        } else {
            // Autocommit: immediately apply deltas to canonical DB, append WAL, and release statement locks
            if !out.deltas.is_empty() {
                for d in &out.deltas {
                    self.db.apply_delta(d);
                }
                let _ = self.wal.append_commit(tx_id, &[String::from(stmt_sql)]);
                self.commit_version = self.commit_version.saturating_add(1);
                self.total_commits = self.total_commits.saturating_add(1);
                self.dirty_for_sqlite_flush = true;
            }
            if !acquired_in_this_stmt.is_empty() {
                self.locks.release_tx_locks(session_id, false);
            }
        }

        Ok(out.result)
    }

    pub fn exec_show_processlist(&self) -> QueryResult {
        let mut rows = Vec::with_capacity(self.sessions.len());
        for s in &self.sessions {
            let lock_cnt = self.locks.lock_count_for_session(s.id);
            let wait_info = self
                .locks
                .waiting_on(s.id)
                .map(|w| format!("Waiting #{} ({})", w.holder, w.scope.table_name()))
                .unwrap_or_else(|| {
                    if let Some(ref tx) = s.tx {
                        format!("In TX #{} (v{}, {} locks)", tx.tx_id, tx.snapshot_ver, lock_cnt)
                    } else {
                        String::from("Idle (MVCC ready)")
                    }
                });
            rows.push(vec![
                Value::Int(s.id as i64),
                Value::Text(s.user.clone()),
                Value::Text(s.host.clone()),
                Value::Text(s.db_name.clone()),
                Value::Text(String::from(s.client_kind.label())),
                Value::Text(wait_info),
                Value::Int(s.queries_run as i64),
                Value::Text(s.last_sql.clone()),
            ]);
        }
        let n = rows.len();
        QueryResult {
            columns: vec![
                String::from("Id"),
                String::from("User"),
                String::from("Host"),
                String::from("db"),
                String::from("Kind"),
                String::from("State"),
                String::from("Queries"),
                String::from("Info"),
            ],
            rows,
            affected_rows: n,
            affected_table: None,
            last_insert_id: 0,
            message: format!("{n} active session(s)"),
            is_mutation: false,
            elapsed_us: 0,
        }
    }

    pub fn exec_show_engine_locks(&self) -> QueryResult {
        let mut rows = Vec::with_capacity(self.locks.locks.len() + self.locks.wait_edges.len());
        for l in &self.locks.locks {
            rows.push(vec![
                Value::Int(l.lock_id as i64),
                Value::Int(l.session_id as i64),
                Value::Int(l.tx_id as i64),
                Value::Text(String::from(l.scope.kind_label())),
                Value::Text(String::from(l.scope.table_name())),
                Value::Text(String::from(l.scope.row_key())),
                Value::Text(String::from(l.mode.long_label())),
                Value::Text(String::from("GRANTED")),
            ]);
        }
        for w in &self.locks.wait_edges {
            rows.push(vec![
                Value::Int(0),
                Value::Int(w.waiter as i64),
                Value::Int(w.holder as i64),
                Value::Text(String::from(w.scope.kind_label())),
                Value::Text(String::from(w.scope.table_name())),
                Value::Text(String::from(w.scope.row_key())),
                Value::Text(String::from(w.requested.long_label())),
                Value::Text(format!("WAITING (#{})", w.holder)),
            ]);
        }
        let n = rows.len();
        QueryResult {
            columns: vec![
                String::from("lock_id"),
                String::from("session_id"),
                String::from("tx_or_holder"),
                String::from("scope"),
                String::from("table_name"),
                String::from("row_key"),
                String::from("mode"),
                String::from("status"),
            ],
            rows,
            affected_rows: n,
            affected_table: None,
            last_insert_id: 0,
            message: format!(
                "{} lock(s), {} wait(s), {} deadlocks",
                self.locks.locks.len(),
                self.locks.wait_edges.len(),
                self.locks.deadlocks_detected
            ),
            is_mutation: false,
            elapsed_us: 0,
        }
    }

    fn make_ctx(&self, session_id: u32) -> ExecContext {
        if let Some(s) = self.session(session_id) {
            ExecContext {
                session_id: s.id,
                user: format!("{}@{}", s.user, s.host),
                db_name: s.db_name.clone(),
                autocommit: s.autocommit,
                isolation: String::from(s.isolation.label()),
                last_insert_id: s.last_insert_id,
                last_row_count: s.last_row_count,
                foreign_keys: s.foreign_keys,
                now_unix: 1_798_290_000,
            }
        } else {
            ExecContext::default()
        }
    }

    fn ok_msg(&self, msg: &str, session_id: u32) -> QueryResult {
        let lid = self
            .session(session_id)
            .map(|s| s.last_insert_id)
            .unwrap_or(0);
        QueryResult {
            columns: vec![String::from("status")],
            rows: vec![vec![Value::Text(String::from(msg))]],
            affected_rows: 0,
            affected_table: None,
            last_insert_id: lid,
            message: String::from(msg),
            is_mutation: true,
            elapsed_us: 0,
        }
    }
}
