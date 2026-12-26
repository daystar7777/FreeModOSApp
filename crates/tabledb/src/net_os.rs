//! Bare-metal FreeModOS TCP MySQL v10 Server & Loopback Client over `fmnet` (`netsrv` IPC).
//!
//! Runs completely non-blocking inside the GUI event loop (zero UI stalls) OR standalone in
//! `tabledb serve --port 3306` daemon mode! Supports up to 12 simultaneous TCP MySQL clients
//! connected to `127.0.0.1:3306` (or `0.0.0.0:3306`).

#![cfg(target_os = "none")]
#![deny(clippy::float_arithmetic)]

use crate::{
    mysql_wire::{
        accept_mysql_conn, build_client_handshake_response, build_client_query, build_client_quit,
        parse_handshake_v10, pop_packet, try_decode_server_reply, ConnPhase, MysqlConnState,
        MysqlReply, WireLogEntry,
    },
    session::DbServer,
};
use alloc::{format, string::String, vec::Vec};
use fmnet::NetClient;
use userlib::syscall;

pub const DEFAULT_MYSQL_PORT: u16 = 3306;
const MAX_TCP_CLIENTS: usize = 12;

pub struct TcpMysqlListener {
    client: NetClient,
    listener_id: u32,
    pub bind_ip: [u8; 4],
    pub bound_port: u16,
    pub conns: Vec<MysqlConnState>,
    pub total_accepted: u64,
    pub total_packets_rx: u64,
    pub total_packets_tx: u64,
    pub total_queries: u64,
}

impl TcpMysqlListener {
    /// Bind and listen for MySQL Wire Protocol v10 connections on `bind_ip:port`.
    pub fn start(bind_ip: [u8; 4], port: u16) -> Result<Self, String> {
        let client = NetClient::connect().map_err(|e| format!("netsrv connect failed: {e}"))?;
        let (listener_id, bound_port) = client
            .tcp_listen(bind_ip, port, 16)
            .map_err(|e| format!("tcp_listen(:{port}) failed: {e}"))?;
        Ok(Self {
            client,
            listener_id,
            bind_ip,
            bound_port,
            conns: Vec::new(),
            total_accepted: 0,
            total_packets_rx: 0,
            total_packets_tx: 0,
            total_queries: 0,
        })
    }

    pub fn bind_label(&self) -> String {
        format!(
            "{}.{}.{}.{}:{}",
            self.bind_ip[0], self.bind_ip[1], self.bind_ip[2], self.bind_ip[3], self.bound_port
        )
    }

    /// Non-blocking service tick: accept waiting peers, read incoming MySQL packets, execute
    /// against `server`, flush outgoing replies, and clean up disconnected sockets.
    pub fn poll_once(&mut self, server: &mut DbServer) -> Vec<WireLogEntry> {
        let mut logs = Vec::new();

        // 1. Accept pending TCP connections non-blockingly
        for _ in 0..4 {
            if self.conns.len() >= MAX_TCP_CLIENTS {
                break;
            }
            match self.client.tcp_accept(self.listener_id, true) {
                Ok(Some((sock_id, ip, port))) => {
                    let peer = format!("{}.{}.{}.{}:{port}", ip[0], ip[1], ip[2], ip[3]);
                    match accept_mysql_conn(server, sock_id, peer.clone()) {
                        Ok(conn) => {
                            let sid = conn.session_id;
                            self.total_accepted += 1;
                            self.total_packets_tx += 1;
                            self.conns.push(conn);
                            logs.push(WireLogEntry {
                                session_id: sid,
                                peer,
                                summary: String::from("TCP CONNECT -> Handshake v10 sent"),
                                is_error: false,
                            });
                        }
                        Err(err) => {
                            self.client.close(sock_id);
                            logs.push(WireLogEntry {
                                session_id: 0,
                                peer,
                                summary: format!("REJECT: {}", err.message),
                                is_error: true,
                            });
                        }
                    }
                }
                Ok(None) => break,
                Err(_) => break,
            }
        }

        // 2. Service each active TCP client non-blockingly
        let mut rx_chunk = [0u8; 4096];
        let mut to_remove = Vec::new();

        for (idx, conn) in self.conns.iter_mut().enumerate() {
            // Flush pending tx_buf first
            if !conn.tx_buf.is_empty() {
                match self.client.send_nb(conn.sock_id, &conn.tx_buf) {
                    Ok(n) if n > 0 => {
                        conn.tx_buf.drain(..n);
                    }
                    Ok(_) => {}
                    Err(_) => {
                        conn.phase = ConnPhase::Closed;
                    }
                }
            }

            if conn.phase == ConnPhase::Closed {
                to_remove.push(idx);
                continue;
            }

            // Read incoming bytes non-blockingly
            match self.client.recv(conn.sock_id, &mut rx_chunk, true) {
                Ok(Some(0)) => {
                    // Peer closed TCP stream cleanly
                    conn.phase = ConnPhase::Closed;
                    to_remove.push(idx);
                }
                Ok(Some(n)) => {
                    let prev_rx = conn.packets_rx;
                    let prev_tx = conn.packets_tx;
                    let prev_q = conn.queries_handled;
                    let mut entry_logs = conn.feed_bytes(&rx_chunk[..n], server);
                    self.total_packets_rx += conn.packets_rx.saturating_sub(prev_rx);
                    self.total_packets_tx += conn.packets_tx.saturating_sub(prev_tx);
                    self.total_queries += conn.queries_handled.saturating_sub(prev_q);
                    logs.append(&mut entry_logs);

                    // Immediately flush generated reply bytes
                    if !conn.tx_buf.is_empty() {
                        if let Ok(sent) = self.client.send_nb(conn.sock_id, &conn.tx_buf) {
                            if sent > 0 {
                                conn.tx_buf.drain(..sent);
                            }
                        }
                    }
                    if conn.phase == ConnPhase::Closed && conn.tx_buf.is_empty() {
                        to_remove.push(idx);
                    }
                }
                Ok(None) => {} // WouldBlock
                Err(_) => {
                    conn.phase = ConnPhase::Closed;
                    to_remove.push(idx);
                }
            }
        }

        // 3. Remove closed connections & release their MVCC sessions + locks
        to_remove.sort_unstable();
        to_remove.dedup();
        for idx in to_remove.into_iter().rev() {
            let conn = self.conns.remove(idx);
            self.client.close(conn.sock_id);
            server.close_session(conn.session_id);
        }

        logs
    }

    pub fn stop(mut self, server: &mut DbServer) {
        for conn in self.conns.drain(..) {
            self.client.close(conn.sock_id);
            server.close_session(conn.session_id);
        }
        self.client.close(self.listener_id);
    }
}

/// Bare-metal MySQL Wire Protocol v10 TCP client (`tabledb client --port 3306 "<SQL>"`).
/// Connects to `ip:port`, completes Handshake v10, executes `sql`, and returns `(server_ver, reply)`.
pub fn run_mysql_tcp_query(
    ip: [u8; 4],
    port: u16,
    user: &str,
    db: &str,
    sql: &str,
) -> Result<(String, MysqlReply), String> {
    let client = NetClient::connect().map_err(|e| format!("netsrv connect failed: {e}"))?;
    let sock = client
        .tcp_connect(ip, port)
        .map_err(|e| format!("tcp_connect({}.{}.{}.{}:{port}) failed: {e}", ip[0], ip[1], ip[2], ip[3]))?;

    let res = run_mysql_tcp_session(&client, sock, user, db, sql);
    let _ = client.send_all(sock, &build_client_quit());
    client.close(sock);
    res
}

fn recv_some_blocking(
    client: &NetClient,
    sock: u32,
    buf: &mut Vec<u8>,
    timeout_ticks: u64,
) -> Result<usize, String> {
    let deadline = syscall::ticks().saturating_add(timeout_ticks.max(10));
    let mut chunk = [0u8; 4096];
    loop {
        if syscall::ticks() >= deadline {
            return Err(String::from("TCP read timeout"));
        }
        match client.recv(sock, &mut chunk, true) {
            Ok(Some(0)) => return Err(String::from("Connection closed by peer")),
            Ok(Some(n)) => {
                buf.extend_from_slice(&chunk[..n]);
                return Ok(n);
            }
            Ok(None) => {
                let _ = syscall::sleep_ticks(1);
            }
            Err(e) => return Err(format!("TCP recv failed: {e}")),
        }
    }
}

fn run_mysql_tcp_session(
    client: &NetClient,
    sock: u32,
    user: &str,
    db: &str,
    sql: &str,
) -> Result<(String, MysqlReply), String> {
    let mut rx = Vec::new();
    // 1. Read Server Handshake v10
    let hs_payload = loop {
        if let Some((_, pl)) = pop_packet(&mut rx) {
            break pl;
        }
        recv_some_blocking(client, sock, &mut rx, 500)?;
    };
    let (server_ver, _cid) =
        parse_handshake_v10(&hs_payload).ok_or_else(|| String::from("Invalid Handshake v10"))?;

    // 2. Send HandshakeResponse41 & wait for OK
    let hr = build_client_handshake_response(user, db, true);
    client
        .send_all(sock, &hr)
        .map_err(|e| format!("send handshake failed: {e}"))?;
    let auth_reply = loop {
        if let Some(rep) = try_decode_server_reply(&mut rx, true) {
            break rep;
        }
        recv_some_blocking(client, sock, &mut rx, 500)?;
    };
    if let MysqlReply::Err { code, message, .. } = auth_reply {
        return Err(format!("MySQL auth error {code}: {message}"));
    }

    // 3. Send COM_QUERY & read reply
    client
        .send_all(sock, &build_client_query(sql))
        .map_err(|e| format!("send query failed: {e}"))?;
    let query_reply = loop {
        if let Some(rep) = try_decode_server_reply(&mut rx, true) {
            break rep;
        }
        recv_some_blocking(client, sock, &mut rx, 800)?;
    };
    Ok((server_ver, query_reply))
}
