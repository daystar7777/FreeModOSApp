//! Pure `no_std + alloc` MySQL Wire Protocol v10 Server State Machine & Client Codec (`TCP 3306`).
//!
//! Compatible with standard MySQL 8.0 / 5.7 clients (`mysql` CLI, PyMySQL, SQLAlchemy, Go, DBeaver):
//! - Initial Handshake v10 (`8.0.39-TableDB-1.0.0`, `utf8mb4`, `mysql_native_password`)
//! - `HandshakeResponse41` parsing & `CLIENT_DEPRECATE_EOF` negotiation
//! - `COM_QUIT`, `COM_INIT_DB`, `COM_QUERY`, `COM_PING`, `COM_FIELD_LIST`
//! - Full Text Resultset framing (`ColumnDefinition41`, `TextResultsetRow`, `OK_Packet`, `EOF_Packet`, `ERR_Packet`)
//! - Built-in `MysqlClientCodec` for bare-metal loopback `tabledb client` & automated tests.

#![deny(clippy::float_arithmetic)]

use crate::{
    mvcc::ClientKind,
    session::DbServer,
    sql::{QueryResult, SqlError, Value, SERVER_VERSION},
};
use alloc::{format, string::String, vec::Vec};

// MySQL Capability Flags
pub const CLIENT_LONG_PASSWORD: u32 = 0x0000_0001;
pub const CLIENT_FOUND_ROWS: u32 = 0x0000_0002;
pub const CLIENT_LONG_FLAG: u32 = 0x0000_0004;
pub const CLIENT_CONNECT_WITH_DB: u32 = 0x0000_0008;
pub const CLIENT_PROTOCOL_41: u32 = 0x0000_0200;
pub const CLIENT_TRANSACTIONS: u32 = 0x0000_2000;
pub const CLIENT_SECURE_CONNECTION: u32 = 0x0000_8000;
pub const CLIENT_MULTI_STATEMENTS: u32 = 0x0001_0000;
pub const CLIENT_MULTI_RESULTS: u32 = 0x0002_0000;
pub const CLIENT_PLUGIN_AUTH: u32 = 0x0008_0000;
pub const CLIENT_PLUGIN_AUTH_LENENC_CLIENT_DATA: u32 = 0x0020_0000;
pub const CLIENT_DEPRECATE_EOF: u32 = 0x0100_0000;

// MySQL Server Status Flags
pub const SERVER_STATUS_IN_TRANS: u16 = 0x0001;
pub const SERVER_STATUS_AUTOCOMMIT: u16 = 0x0002;

// MySQL Command Bytes
pub const COM_QUIT: u8 = 0x01;
pub const COM_INIT_DB: u8 = 0x02;
pub const COM_QUERY: u8 = 0x03;
pub const COM_FIELD_LIST: u8 = 0x04;
pub const COM_PING: u8 = 0x0E;

// MySQL Field Types
pub const MYSQL_TYPE_LONGLONG: u8 = 0x08;
pub const MYSQL_TYPE_NEWDECIMAL: u8 = 0xF6;
pub const MYSQL_TYPE_VAR_STRING: u8 = 0xFD;

pub const CHARSET_UTF8MB4_GENERAL_CI: u8 = 45;

// ============================================================================
// Length-Encoded Primitives & Packet Framing
// ============================================================================

pub fn write_lenenc_int(out: &mut Vec<u8>, v: u64) {
    if v < 251 {
        out.push(v as u8);
    } else if v < 65_536 {
        out.push(0xFC);
        out.extend_from_slice(&(v as u16).to_le_bytes());
    } else if v < 16_777_216 {
        out.push(0xFD);
        let b = (v as u32).to_le_bytes();
        out.extend_from_slice(&b[..3]);
    } else {
        out.push(0xFE);
        out.extend_from_slice(&v.to_le_bytes());
    }
}

pub fn read_lenenc_int(buf: &[u8]) -> Option<(u64, usize)> {
    let first = *buf.first()?;
    if first < 0xFB {
        Some((first as u64, 1))
    } else if first == 0xFC && buf.len() >= 3 {
        Some((u16::from_le_bytes([buf[1], buf[2]]) as u64, 3))
    } else if first == 0xFD && buf.len() >= 4 {
        Some((u32::from_le_bytes([buf[1], buf[2], buf[3], 0]) as u64, 4))
    } else if first == 0xFE && buf.len() >= 9 {
        Some((
            u64::from_le_bytes([
                buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7], buf[8],
            ]),
            9,
        ))
    } else {
        None
    }
}

pub fn write_lenenc_str(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    write_lenenc_int(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

pub fn frame_packet(seq: u8, payload: &[u8]) -> Vec<u8> {
    let len = payload.len();
    let mut pkt = Vec::with_capacity(4 + len);
    pkt.push((len & 0xFF) as u8);
    pkt.push(((len >> 8) & 0xFF) as u8);
    pkt.push(((len >> 16) & 0xFF) as u8);
    pkt.push(seq);
    pkt.extend_from_slice(payload);
    pkt
}

/// Try to pop one complete MySQL packet `(seq, payload)` from an incoming byte buffer.
pub fn pop_packet(buf: &mut Vec<u8>) -> Option<(u8, Vec<u8>)> {
    if buf.len() < 4 {
        return None;
    }
    let len = (buf[0] as usize) | ((buf[1] as usize) << 8) | ((buf[2] as usize) << 16);
    if buf.len() < 4 + len {
        return None;
    }
    let seq = buf[3];
    let payload = buf[4..4 + len].to_vec();
    buf.drain(..4 + len);
    Some((seq, payload))
}

// ============================================================================
// Server Packet Builders
// ============================================================================

pub fn build_handshake_v10(conn_id: u32) -> Vec<u8> {
    let caps: u32 = CLIENT_LONG_PASSWORD
        | CLIENT_FOUND_ROWS
        | CLIENT_LONG_FLAG
        | CLIENT_CONNECT_WITH_DB
        | CLIENT_PROTOCOL_41
        | CLIENT_TRANSACTIONS
        | CLIENT_SECURE_CONNECTION
        | CLIENT_MULTI_STATEMENTS
        | CLIENT_MULTI_RESULTS
        | CLIENT_PLUGIN_AUTH
        | CLIENT_DEPRECATE_EOF;
    let caps_lo = (caps & 0xFFFF) as u16;
    let caps_hi = ((caps >> 16) & 0xFFFF) as u16;

    let mut pl = Vec::with_capacity(96);
    pl.push(0x0A); // protocol version 10
    pl.extend_from_slice(SERVER_VERSION.as_bytes());
    pl.push(0);
    pl.extend_from_slice(&conn_id.to_le_bytes());
    // 8-byte auth salt part 1 (printable ASCII, never 0)
    pl.extend_from_slice(b"TDB10001");
    pl.push(0); // filler
    pl.extend_from_slice(&caps_lo.to_le_bytes());
    pl.push(CHARSET_UTF8MB4_GENERAL_CI);
    pl.extend_from_slice(&SERVER_STATUS_AUTOCOMMIT.to_le_bytes());
    pl.extend_from_slice(&caps_hi.to_le_bytes());
    pl.push(21); // auth_plugin_data_len (8 + 12 + 1)
    pl.extend_from_slice(&[0u8; 10]); // reserved
    // 12-byte auth salt part 2 + NUL terminator
    pl.extend_from_slice(b"TABLEDBMVCC1\0");
    pl.extend_from_slice(b"mysql_native_password\0");

    frame_packet(0, &pl)
}

pub fn build_ok_packet(
    seq: u8,
    affected_rows: u64,
    last_insert_id: u64,
    status_flags: u16,
    info: &str,
) -> Vec<u8> {
    let mut pl = Vec::with_capacity(16 + info.len());
    pl.push(0x00);
    write_lenenc_int(&mut pl, affected_rows);
    write_lenenc_int(&mut pl, last_insert_id);
    pl.extend_from_slice(&status_flags.to_le_bytes());
    pl.extend_from_slice(&0u16.to_le_bytes()); // warnings
    if !info.is_empty() {
        pl.extend_from_slice(info.as_bytes());
    }
    frame_packet(seq, &pl)
}

pub fn build_eof_packet(seq: u8, status_flags: u16, deprecate_eof: bool) -> Vec<u8> {
    if deprecate_eof {
        let mut pl = Vec::with_capacity(7);
        pl.push(0xFE);
        pl.push(0x00); // affected
        pl.push(0x00); // last_insert_id
        pl.extend_from_slice(&status_flags.to_le_bytes());
        pl.extend_from_slice(&0u16.to_le_bytes()); // warnings
        frame_packet(seq, &pl)
    } else {
        let mut pl = Vec::with_capacity(5);
        pl.push(0xFE);
        pl.extend_from_slice(&0u16.to_le_bytes()); // warnings
        pl.extend_from_slice(&status_flags.to_le_bytes());
        frame_packet(seq, &pl)
    }
}

pub fn build_err_packet(seq: u8, err: &SqlError) -> Vec<u8> {
    let mut pl = Vec::with_capacity(16 + err.message.len());
    pl.push(0xFF);
    pl.extend_from_slice(&err.code.to_le_bytes());
    pl.push(b'#');
    let state = err.sql_state.as_bytes();
    for i in 0..5 {
        pl.push(state.get(i).copied().unwrap_or(b'0'));
    }
    pl.extend_from_slice(err.message.as_bytes());
    frame_packet(seq, &pl)
}

fn infer_mysql_col_type(res: &QueryResult, col_idx: usize) -> (u8, u8) {
    for row in &res.rows {
        match row.get(col_idx) {
            Some(Value::Int(_)) => return (MYSQL_TYPE_LONGLONG, 0),
            Some(Value::Dec(_)) => return (MYSQL_TYPE_NEWDECIMAL, 4),
            Some(Value::Text(_)) => return (MYSQL_TYPE_VAR_STRING, 0),
            _ => continue,
        }
    }
    (MYSQL_TYPE_VAR_STRING, 0)
}

pub fn build_resultset_packets(
    start_seq: u8,
    db_name: &str,
    res: &QueryResult,
    status_flags: u16,
    deprecate_eof: bool,
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut seq = start_seq;

    // 1. Column count packet
    let mut cnt_pl = Vec::new();
    write_lenenc_int(&mut cnt_pl, res.columns.len() as u64);
    out.extend_from_slice(&frame_packet(seq, &cnt_pl));
    seq = seq.wrapping_add(1);

    let tbl = res.affected_table.as_deref().unwrap_or("");

    // 2. ColumnDefinition41 packets
    for (ci, col_name) in res.columns.iter().enumerate() {
        let (col_type, decimals) = infer_mysql_col_type(res, ci);
        let mut pl = Vec::with_capacity(64 + col_name.len() * 2);
        write_lenenc_str(&mut pl, "def");
        write_lenenc_str(&mut pl, db_name);
        write_lenenc_str(&mut pl, tbl);
        write_lenenc_str(&mut pl, tbl);
        write_lenenc_str(&mut pl, col_name);
        write_lenenc_str(&mut pl, col_name);
        pl.push(0x0C); // length of fixed fields
        pl.extend_from_slice(&(CHARSET_UTF8MB4_GENERAL_CI as u16).to_le_bytes());
        pl.extend_from_slice(&256u32.to_le_bytes()); // column_length
        pl.push(col_type);
        pl.extend_from_slice(&0u16.to_le_bytes()); // flags
        pl.push(decimals);
        pl.extend_from_slice(&0u16.to_le_bytes()); // filler
        out.extend_from_slice(&frame_packet(seq, &pl));
        seq = seq.wrapping_add(1);
    }

    // 3. Intermediate EOF (only when CLIENT_DEPRECATE_EOF is NOT negotiated)
    if !deprecate_eof {
        out.extend_from_slice(&build_eof_packet(seq, status_flags, false));
        seq = seq.wrapping_add(1);
    }

    // 4. Text Resultset Rows
    for row in &res.rows {
        let mut pl = Vec::new();
        for ci in 0..res.columns.len() {
            match row.get(ci) {
                None | Some(Value::Null) => pl.push(0xFB),
                Some(v) => write_lenenc_str(&mut pl, &v.display()),
            }
        }
        out.extend_from_slice(&frame_packet(seq, &pl));
        seq = seq.wrapping_add(1);
    }

    // 5. Final EOF / OK-EOF packet
    out.extend_from_slice(&build_eof_packet(seq, status_flags, deprecate_eof));
    out
}

// ============================================================================
// Per-Connection Server Protocol State Machine
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnPhase {
    AwaitHandshake,
    Command,
    Closed,
}

#[derive(Debug, Clone)]
pub struct MysqlConnState {
    pub sock_id: u32,
    pub peer_addr: String,
    pub session_id: u32,
    pub phase: ConnPhase,
    pub client_caps: u32,
    pub rx_buf: Vec<u8>,
    pub tx_buf: Vec<u8>,
    pub packets_rx: u64,
    pub packets_tx: u64,
    pub queries_handled: u64,
}

#[derive(Debug, Clone)]
pub struct WireLogEntry {
    pub session_id: u32,
    pub peer: String,
    pub summary: String,
    pub is_error: bool,
}

impl MysqlConnState {
    /// Create a new connection state bound to `session_id` and queue the initial Handshake v10.
    pub fn new(sock_id: u32, peer_addr: String, session_id: u32) -> Self {
        let hs = build_handshake_v10(session_id);
        Self {
            sock_id,
            peer_addr,
            session_id,
            phase: ConnPhase::AwaitHandshake,
            client_caps: 0,
            rx_buf: Vec::new(),
            tx_buf: hs,
            packets_rx: 0,
            packets_tx: 1,
            queries_handled: 0,
        }
    }

    pub fn deprecate_eof(&self) -> bool {
        (self.client_caps & CLIENT_DEPRECATE_EOF) != 0
    }

    /// Feed newly received TCP bytes and process every complete MySQL packet against `server`.
    /// Returns optional log lines for telemetry/UI.
    pub fn feed_bytes(&mut self, bytes: &[u8], server: &mut DbServer) -> Vec<WireLogEntry> {
        let mut logs = Vec::new();
        self.rx_buf.extend_from_slice(bytes);

        while self.phase != ConnPhase::Closed {
            let Some((seq, payload)) = pop_packet(&mut self.rx_buf) else {
                break;
            };
            self.packets_rx = self.packets_rx.saturating_add(1);
            match self.phase {
                ConnPhase::AwaitHandshake => {
                    self.handle_handshake_response(seq, &payload, server, &mut logs);
                }
                ConnPhase::Command => {
                    self.handle_command(seq, &payload, server, &mut logs);
                }
                ConnPhase::Closed => break,
            }
        }
        logs
    }

    fn handle_handshake_response(
        &mut self,
        seq: u8,
        payload: &[u8],
        server: &mut DbServer,
        logs: &mut Vec<WireLogEntry>,
    ) {
        if payload.len() < 32 {
            let err = SqlError::new(1043, "08S01", "Bad handshake packet");
            self.tx_buf
                .extend_from_slice(&build_err_packet(seq.wrapping_add(1), &err));
            self.packets_tx += 1;
            self.phase = ConnPhase::Closed;
            return;
        }
        let client_caps =
            u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
        self.client_caps = client_caps;

        // Parse NUL-terminated username starting at offset 32
        let mut pos = 32usize;
        let user_end = payload[pos..]
            .iter()
            .position(|&b| b == 0)
            .map(|rel| pos + rel)
            .unwrap_or(payload.len());
        let user = core::str::from_utf8(&payload[pos..user_end]).unwrap_or("root");
        pos = (user_end + 1).min(payload.len());

        // Skip auth response bytes
        if (client_caps & CLIENT_PLUGIN_AUTH_LENENC_CLIENT_DATA) != 0 {
            if let Some((alen, consumed)) = read_lenenc_int(&payload[pos..]) {
                pos = (pos + consumed + alen as usize).min(payload.len());
            }
        } else if (client_caps & CLIENT_SECURE_CONNECTION) != 0 {
            if let Some(&alen) = payload.get(pos) {
                pos = (pos + 1 + alen as usize).min(payload.len());
            }
        } else if let Some(rel) = payload[pos..].iter().position(|&b| b == 0) {
            pos = (pos + rel + 1).min(payload.len());
        }

        // Optional initial database name
        let mut init_db = None;
        if (client_caps & CLIENT_CONNECT_WITH_DB) != 0 && pos < payload.len() {
            let db_end = payload[pos..]
                .iter()
                .position(|&b| b == 0)
                .map(|rel| pos + rel)
                .unwrap_or(payload.len());
            let db = core::str::from_utf8(&payload[pos..db_end]).unwrap_or("");
            if !db.is_empty() {
                init_db = Some(String::from(db));
            }
        }

        if let Some(sess) = server.session_mut(self.session_id) {
            if !user.is_empty() {
                sess.user = String::from(user);
            }
            if let Some(ref dbn) = init_db {
                sess.db_name = dbn.clone();
            }
        }

        let status = self.status_flags(server);
        self.tx_buf
            .extend_from_slice(&build_ok_packet(seq.wrapping_add(1), 0, 0, status, ""));
        self.packets_tx += 1;
        self.phase = ConnPhase::Command;

        logs.push(WireLogEntry {
            session_id: self.session_id,
            peer: self.peer_addr.clone(),
            summary: format!(
                "AUTH OK user={} db={} (caps=0x{:08x})",
                if user.is_empty() { "root" } else { user },
                init_db.as_deref().unwrap_or("tabledb"),
                client_caps
            ),
            is_error: false,
        });
    }

    fn handle_command(
        &mut self,
        seq: u8,
        payload: &[u8],
        server: &mut DbServer,
        logs: &mut Vec<WireLogEntry>,
    ) {
        let Some(&cmd) = payload.first() else {
            return;
        };
        let body = &payload[1..];
        let reply_seq = seq.wrapping_add(1);

        match cmd {
            COM_QUIT => {
                self.phase = ConnPhase::Closed;
                logs.push(WireLogEntry {
                    session_id: self.session_id,
                    peer: self.peer_addr.clone(),
                    summary: String::from("COM_QUIT (session closed, locks released)"),
                    is_error: false,
                });
            }
            COM_PING => {
                let status = self.status_flags(server);
                self.tx_buf
                    .extend_from_slice(&build_ok_packet(reply_seq, 0, 0, status, ""));
                self.packets_tx += 1;
                logs.push(WireLogEntry {
                    session_id: self.session_id,
                    peer: self.peer_addr.clone(),
                    summary: String::from("COM_PING -> OK"),
                    is_error: false,
                });
            }
            COM_INIT_DB => {
                let db_name = core::str::from_utf8(body).unwrap_or("tabledb").trim();
                let _ = server.execute_in_session(self.session_id, &format!("USE `{db_name}`"));
                let status = self.status_flags(server);
                self.tx_buf
                    .extend_from_slice(&build_ok_packet(reply_seq, 0, 0, status, ""));
                self.packets_tx += 1;
                logs.push(WireLogEntry {
                    session_id: self.session_id,
                    peer: self.peer_addr.clone(),
                    summary: format!("COM_INIT_DB `{db_name}` -> OK"),
                    is_error: false,
                });
            }
            COM_QUERY => {
                let sql = core::str::from_utf8(body).unwrap_or("").trim();
                self.queries_handled = self.queries_handled.saturating_add(1);
                let short_sql: String = sql.chars().take(68).collect();
                match server.execute_in_session(self.session_id, sql) {
                    Ok(res) => {
                        let status = self.status_flags(server);
                        if res.is_mutation {
                            self.tx_buf.extend_from_slice(&build_ok_packet(
                                reply_seq,
                                res.affected_rows as u64,
                                res.last_insert_id.max(0) as u64,
                                status,
                                "",
                            ));
                            self.packets_tx += 1;
                        } else {
                            let dbn = server
                                .session(self.session_id)
                                .map(|s| s.db_name.clone())
                                .unwrap_or_else(|| String::from("tabledb"));
                            let pkts = build_resultset_packets(
                                reply_seq,
                                &dbn,
                                &res,
                                status,
                                self.deprecate_eof(),
                            );
                            self.tx_buf.extend_from_slice(&pkts);
                            self.packets_tx += (res.columns.len() + res.rows.len() + 3) as u64;
                        }
                        logs.push(WireLogEntry {
                            session_id: self.session_id,
                            peer: self.peer_addr.clone(),
                            summary: format!("SQL: {short_sql} -> {}", res.message),
                            is_error: false,
                        });
                    }
                    Err(err) => {
                        self.tx_buf
                            .extend_from_slice(&build_err_packet(reply_seq, &err));
                        self.packets_tx += 1;
                        logs.push(WireLogEntry {
                            session_id: self.session_id,
                            peer: self.peer_addr.clone(),
                            summary: format!("ERR {}: {} ({short_sql})", err.code, err.message),
                            is_error: true,
                        });
                    }
                }
            }
            COM_FIELD_LIST => {
                let tname = body
                    .split(|&b| b == 0)
                    .next()
                    .and_then(|b| core::str::from_utf8(b).ok())
                    .unwrap_or("");
                let status = self.status_flags(server);
                match server.execute_in_session(self.session_id, &format!("SHOW COLUMNS FROM `{tname}`")) {
                    Ok(res) => {
                        let mut seq_cur = reply_seq;
                        for r in &res.rows {
                            let col_name = r.first().map(Value::display).unwrap_or_default();
                            let mut pl = Vec::new();
                            write_lenenc_str(&mut pl, "def");
                            write_lenenc_str(&mut pl, "tabledb");
                            write_lenenc_str(&mut pl, tname);
                            write_lenenc_str(&mut pl, tname);
                            write_lenenc_str(&mut pl, &col_name);
                            write_lenenc_str(&mut pl, &col_name);
                            pl.push(0x0C);
                            pl.extend_from_slice(&(CHARSET_UTF8MB4_GENERAL_CI as u16).to_le_bytes());
                            pl.extend_from_slice(&256u32.to_le_bytes());
                            pl.push(MYSQL_TYPE_VAR_STRING);
                            pl.extend_from_slice(&0u16.to_le_bytes());
                            pl.push(0);
                            pl.extend_from_slice(&0u16.to_le_bytes());
                            self.tx_buf.extend_from_slice(&frame_packet(seq_cur, &pl));
                            seq_cur = seq_cur.wrapping_add(1);
                        }
                        self.tx_buf
                            .extend_from_slice(&build_eof_packet(seq_cur, status, self.deprecate_eof()));
                        self.packets_tx += (res.rows.len() + 1) as u64;
                    }
                    Err(err) => {
                        self.tx_buf
                            .extend_from_slice(&build_err_packet(reply_seq, &err));
                        self.packets_tx += 1;
                    }
                }
            }
            other => {
                let err = SqlError::new(
                    1047,
                    "08S01",
                    format!("Unsupported MySQL command 0x{other:02x}"),
                );
                self.tx_buf
                    .extend_from_slice(&build_err_packet(reply_seq, &err));
                self.packets_tx += 1;
            }
        }
    }

    fn status_flags(&self, server: &DbServer) -> u16 {
        let mut flags = 0u16;
        if let Some(s) = server.session(self.session_id) {
            if s.tx.is_some() {
                flags |= SERVER_STATUS_IN_TRANS;
            }
            if s.autocommit {
                flags |= SERVER_STATUS_AUTOCOMMIT;
            }
        }
        flags
    }
}

/// Helper to accept a new TCP MySQL connection into `DbServer`.
pub fn accept_mysql_conn(
    server: &mut DbServer,
    sock_id: u32,
    peer_addr: String,
) -> Result<MysqlConnState, SqlError> {
    let name = format!("mysql#{}", server.next_session_id);
    let sid = server.open_session(&name, "root", &peer_addr, ClientKind::TcpMysql)?;
    Ok(MysqlConnState::new(sock_id, peer_addr, sid))
}

// ============================================================================
// Built-in MySQL Wire Client Codec (for Loopback Tests & `tabledb client`)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MysqlReply {
    Ok {
        affected_rows: u64,
        last_insert_id: u64,
        status_flags: u16,
    },
    Err {
        code: u16,
        sql_state: String,
        message: String,
    },
    ResultSet {
        columns: Vec<String>,
        rows: Vec<Vec<Option<String>>>,
    },
}

pub fn build_client_handshake_response(user: &str, db: &str, deprecate_eof: bool) -> Vec<u8> {
    let mut caps = CLIENT_LONG_PASSWORD
        | CLIENT_FOUND_ROWS
        | CLIENT_LONG_FLAG
        | CLIENT_PROTOCOL_41
        | CLIENT_TRANSACTIONS
        | CLIENT_SECURE_CONNECTION
        | CLIENT_MULTI_STATEMENTS
        | CLIENT_MULTI_RESULTS
        | CLIENT_PLUGIN_AUTH;
    if !db.is_empty() {
        caps |= CLIENT_CONNECT_WITH_DB;
    }
    if deprecate_eof {
        caps |= CLIENT_DEPRECATE_EOF;
    }
    let mut pl = Vec::with_capacity(64 + user.len() + db.len());
    pl.extend_from_slice(&caps.to_le_bytes());
    pl.extend_from_slice(&(16 * 1024 * 1024u32).to_le_bytes());
    pl.push(CHARSET_UTF8MB4_GENERAL_CI);
    pl.extend_from_slice(&[0u8; 23]);
    pl.extend_from_slice(user.as_bytes());
    pl.push(0);
    pl.push(0); // empty auth len
    if !db.is_empty() {
        pl.extend_from_slice(db.as_bytes());
        pl.push(0);
    }
    pl.extend_from_slice(b"mysql_native_password\0");
    frame_packet(1, &pl)
}

pub fn build_client_query(sql: &str) -> Vec<u8> {
    let mut pl = Vec::with_capacity(1 + sql.len());
    pl.push(COM_QUERY);
    pl.extend_from_slice(sql.as_bytes());
    frame_packet(0, &pl)
}

pub fn build_client_ping() -> Vec<u8> {
    frame_packet(0, &[COM_PING])
}

pub fn build_client_quit() -> Vec<u8> {
    frame_packet(0, &[COM_QUIT])
}

/// Parse server handshake v10 packet payload -> `(server_version, conn_id)`.
pub fn parse_handshake_v10(payload: &[u8]) -> Option<(String, u32)> {
    if payload.first().copied()? != 0x0A {
        return None;
    }
    let ver_end = payload[1..].iter().position(|&b| b == 0)? + 1;
    let ver = String::from(core::str::from_utf8(&payload[1..ver_end]).ok()?);
    let cid_off = ver_end + 1;
    if cid_off + 4 > payload.len() {
        return None;
    }
    let cid = u32::from_le_bytes([
        payload[cid_off],
        payload[cid_off + 1],
        payload[cid_off + 2],
        payload[cid_off + 3],
    ]);
    Some((ver, cid))
}

/// Decode a complete server reply from `rx_buf` (OK, ERR, or full Text ResultSet).
pub fn try_decode_server_reply(rx_buf: &mut Vec<u8>, deprecate_eof: bool) -> Option<MysqlReply> {
    // Peek first packet without consuming unless complete
    if rx_buf.len() < 4 {
        return None;
    }
    let first_len = (rx_buf[0] as usize) | ((rx_buf[1] as usize) << 8) | ((rx_buf[2] as usize) << 16);
    if rx_buf.len() < 4 + first_len {
        return None;
    }
    let first_type = *rx_buf.get(4)?;

    if first_type == 0x00 && first_len >= 7 {
        let (_, pl) = pop_packet(rx_buf)?;
        let (aff, c1) = read_lenenc_int(&pl[1..])?;
        let (lid, c2) = read_lenenc_int(&pl[1 + c1..])?;
        let off = 1 + c1 + c2;
        let status_flags = if off + 2 <= pl.len() {
            u16::from_le_bytes([pl[off], pl[off + 1]])
        } else {
            0
        };
        return Some(MysqlReply::Ok {
            affected_rows: aff,
            last_insert_id: lid,
            status_flags,
        });
    }

    if first_type == 0xFF && first_len >= 3 {
        let (_, pl) = pop_packet(rx_buf)?;
        let code = u16::from_le_bytes([pl[1], pl[2]]);
        let (sql_state, msg_off) = if pl.get(3) == Some(&b'#') && pl.len() >= 9 {
            (
                String::from(core::str::from_utf8(&pl[4..9]).unwrap_or("HY000")),
                9usize,
            )
        } else {
            (String::from("HY000"), 3usize)
        };
        let message = String::from(core::str::from_utf8(&pl[msg_off..]).unwrap_or(""));
        return Some(MysqlReply::Err {
            code,
            sql_state,
            message,
        });
    }

    // Text Resultset: inspect full packet sequence in a clone first so partial reads stay buffered
    let mut probe = rx_buf.clone();
    let (_, cnt_pl) = pop_packet(&mut probe)?;
    let (col_count_u64, _) = read_lenenc_int(&cnt_pl)?;
    let col_count = col_count_u64 as usize;

    let mut columns = Vec::with_capacity(col_count);
    for _ in 0..col_count {
        let (_, cpl) = pop_packet(&mut probe)?;
        let mut p = 0usize;
        let mut name = String::new();
        for field_idx in 0..6 {
            let (slen, used) = read_lenenc_int(&cpl[p..])?;
            p += used;
            let end = p.checked_add(slen as usize)?;
            if end > cpl.len() {
                return None;
            }
            if field_idx == 4 {
                name = String::from(core::str::from_utf8(&cpl[p..end]).unwrap_or(""));
            }
            p = end;
        }
        columns.push(name);
    }

    if !deprecate_eof {
        let (_, eof_pl) = pop_packet(&mut probe)?;
        if eof_pl.first() != Some(&0xFE) {
            return None;
        }
    }

    let mut rows = Vec::new();
    loop {
        let (_, rpl) = pop_packet(&mut probe)?;
        if rpl.first() == Some(&0xFE) && rpl.len() < 9 {
            break;
        }
        if rpl.first() == Some(&0xFF) {
            // Error mid-resultset
            *rx_buf = probe;
            let code = if rpl.len() >= 3 {
                u16::from_le_bytes([rpl[1], rpl[2]])
            } else {
                1105
            };
            return Some(MysqlReply::Err {
                code,
                sql_state: String::from("HY000"),
                message: String::from("Error during resultset"),
            });
        }
        let mut row = Vec::with_capacity(col_count);
        let mut p = 0usize;
        for _ in 0..col_count {
            if rpl.get(p) == Some(&0xFB) {
                row.push(None);
                p += 1;
            } else {
                let (slen, used) = read_lenenc_int(&rpl[p..])?;
                p += used;
                let end = p.checked_add(slen as usize)?;
                if end > rpl.len() {
                    return None;
                }
                row.push(Some(String::from(
                    core::str::from_utf8(&rpl[p..end]).unwrap_or(""),
                )));
                p = end;
            }
        }
        rows.push(row);
    }

    // Whole resultset decoded! Commit buffer consumption
    *rx_buf = probe;
    Some(MysqlReply::ResultSet { columns, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mysql_v10_wire_handshake_query_and_concurrent_sessions() {
        let mut srv = DbServer::starter();
        let mut c1 = accept_mysql_conn(&mut srv, 10, String::from("127.0.0.1:50001")).unwrap();
        let mut c2 = accept_mysql_conn(&mut srv, 11, String::from("127.0.0.1:50002")).unwrap();

        // Client 1 parses Handshake v10 (classic EOF mode)
        let (_, hs1) = pop_packet(&mut c1.tx_buf).unwrap();
        let (ver, cid1) = parse_handshake_v10(&hs1).unwrap();
        assert!(ver.starts_with("8.0.39-TableDB"));
        assert_eq!(cid1, c1.session_id);

        // Client 1 sends HandshakeResponse41 -> receives OK
        let hr1 = build_client_handshake_response("root", "tabledb", false);
        c1.feed_bytes(&hr1, &mut srv);
        assert!(matches!(
            try_decode_server_reply(&mut c1.tx_buf, false),
            Some(MysqlReply::Ok { .. })
        ));

        // Client 2 uses CLIENT_DEPRECATE_EOF = true
        let _ = pop_packet(&mut c2.tx_buf).unwrap();
        let hr2 = build_client_handshake_response("appuser", "tabledb", true);
        c2.feed_bytes(&hr2, &mut srv);
        assert!(matches!(
            try_decode_server_reply(&mut c2.tx_buf, true),
            Some(MysqlReply::Ok { .. })
        ));

        // Client 1 runs SELECT @@version, CONNECTION_ID()
        c1.feed_bytes(&build_client_query("SELECT @@version AS v, CONNECTION_ID() AS cid"), &mut srv);
        match try_decode_server_reply(&mut c1.tx_buf, false) {
            Some(MysqlReply::ResultSet { columns, rows }) => {
                assert_eq!(columns, vec!["v", "cid"]);
                assert_eq!(rows[0][0].as_deref(), Some(SERVER_VERSION));
                assert_eq!(rows[0][1].as_deref(), Some(format!("{cid1}").as_str()));
            }
            other => panic!("Expected ResultSet, got {other:?}"),
        }

        // Concurrent multi-writer over MySQL Wire Protocol:
        // C1 updates row 1, C2 updates row 2 in parallel, C2 hits row 1 lock -> ERR 1205!
        c1.feed_bytes(&build_client_query("BEGIN"), &mut srv);
        assert!(matches!(try_decode_server_reply(&mut c1.tx_buf, false), Some(MysqlReply::Ok { status_flags, .. }) if (status_flags & SERVER_STATUS_IN_TRANS) != 0));

        c2.feed_bytes(&build_client_query("BEGIN"), &mut srv);
        assert!(matches!(try_decode_server_reply(&mut c2.tx_buf, true), Some(MysqlReply::Ok { .. })));

        c1.feed_bytes(&build_client_query("UPDATE apps SET rating = 5.0 WHERE id = 1"), &mut srv);
        assert!(matches!(try_decode_server_reply(&mut c1.tx_buf, false), Some(MysqlReply::Ok { affected_rows: 1, .. })));

        c2.feed_bytes(&build_client_query("UPDATE apps SET rating = 4.2 WHERE id = 2"), &mut srv);
        assert!(matches!(try_decode_server_reply(&mut c2.tx_buf, true), Some(MysqlReply::Ok { affected_rows: 1, .. })));

        // C2 attempts to lock row 1 (held by C1) -> MySQL ERR 1205!
        c2.feed_bytes(&build_client_query("UPDATE apps SET rating = 1.0 WHERE id = 1"), &mut srv);
        match try_decode_server_reply(&mut c2.tx_buf, true) {
            Some(MysqlReply::Err { code, .. }) => assert_eq!(code, 1205),
            other => panic!("Expected ERR 1205, got {other:?}"),
        }

        // Both commit -> BOTH row 1 = 5.0 AND row 2 = 4.2 persist!
        c1.feed_bytes(&build_client_query("COMMIT"), &mut srv);
        let _ = try_decode_server_reply(&mut c1.tx_buf, false);
        c2.feed_bytes(&build_client_query("COMMIT"), &mut srv);
        let _ = try_decode_server_reply(&mut c2.tx_buf, true);

        c1.feed_bytes(&build_client_query("SELECT id, rating FROM apps WHERE id IN (1, 2) ORDER BY id"), &mut srv);
        match try_decode_server_reply(&mut c1.tx_buf, false) {
            Some(MysqlReply::ResultSet { rows, .. }) => {
                assert_eq!(rows[0][1].as_deref(), Some("5.0"));
                assert_eq!(rows[1][1].as_deref(), Some("4.2"));
            }
            other => panic!("Expected ResultSet, got {other:?}"),
        }
    }
}
