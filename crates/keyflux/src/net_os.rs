//! Bare-metal FreeModOS TCP RESP2/RESP3 Server (:6379) & Loopback Client over `fmnet` (`netsrv`).
//!
//! Runs completely non-blocking inside the GUI event loop OR standalone in `keyflux serve`.
//! Supports up to 16 simultaneous TCP clients with live cross-socket Pub/Sub push delivery!

#![cfg(target_os = "none")]
#![deny(clippy::float_arithmetic)]

use crate::{
    resp::{encode_command_vecs, pop_resp_value, RespValue},
    server::{MonitorEntry, RedisServer, MAX_CLIENTS},
};
use alloc::{format, string::String, vec::Vec};
use fmnet::NetClient;
use userlib::syscall;

pub const DEFAULT_REDIS_PORT: u16 = 6379;

pub struct TcpPeerSlot {
    pub sock_id: u32,
    pub client_id: u32,
}

pub struct TcpRedisListener {
    client: NetClient,
    listener_id: u32,
    pub bind_ip: [u8; 4],
    pub bound_port: u16,
    pub peers: Vec<TcpPeerSlot>,
    pub total_accepted: u64,
    pub total_bytes_rx: u64,
    pub total_bytes_tx: u64,
}

impl TcpRedisListener {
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
            peers: Vec::new(),
            total_accepted: 0,
            total_bytes_rx: 0,
            total_bytes_tx: 0,
        })
    }

    pub fn bind_label(&self) -> String {
        format!(
            "{}.{}.{}.{}:{}",
            self.bind_ip[0], self.bind_ip[1], self.bind_ip[2], self.bind_ip[3], self.bound_port
        )
    }

    /// Non-blocking poll tick: accept new TCP clients, read incoming RESP bytes, dispatch against
    /// `server`, and flush `tx_buf` on EVERY connected client (so cross-client Pub/Sub messages
    /// and `MONITOR` lines arrive instantaneously!).
    pub fn poll_once(&mut self, server: &mut RedisServer) -> Vec<MonitorEntry> {
        let mut logs = Vec::new();

        // 1. Accept waiting TCP peers
        for _ in 0..4 {
            if self.peers.len() >= MAX_CLIENTS {
                break;
            }
            match self.client.tcp_accept(self.listener_id, true) {
                Ok(Some((sock_id, ip, port))) => {
                    let peer_str = format!("{}.{}.{}.{}:{port}", ip[0], ip[1], ip[2], ip[3]);
                    match server.open_client(peer_str.clone()) {
                        Ok(client_id) => {
                            self.total_accepted += 1;
                            self.peers.push(TcpPeerSlot { sock_id, client_id });
                            logs.push(MonitorEntry {
                                client_id,
                                peer: peer_str,
                                db: 0,
                                cmd_summary: String::from("TCP CONNECT (RESP2/RESP3)"),
                                is_error: false,
                            });
                        }
                        Err(err) => {
                            let _ = self.client.send_nb(sock_id, &RespValue::err(err).encode(false));
                            self.client.close(sock_id);
                        }
                    }
                }
                Ok(None) | Err(_) => break,
            }
        }

        // 2. Read incoming RESP bytes from each peer
        let mut rx_chunk = [0u8; 4096];
        let mut to_close = Vec::new();
        for (idx, slot) in self.peers.iter().enumerate() {
            match self.client.recv(slot.sock_id, &mut rx_chunk, true) {
                Ok(Some(0)) => {
                    if let Some(c) = server.client_mut(slot.client_id) {
                        c.closed = true;
                    }
                    to_close.push(idx);
                }
                Ok(Some(n)) => {
                    self.total_bytes_rx += n as u64;
                    let mut entry_logs = server.feed_client_bytes(slot.client_id, &rx_chunk[..n]);
                    logs.append(&mut entry_logs);
                }
                Ok(None) => {}
                Err(_) => {
                    if let Some(c) = server.client_mut(slot.client_id) {
                        c.closed = true;
                    }
                    to_close.push(idx);
                }
            }
        }

        // 3. Flush outgoing `tx_buf` on ALL peers (delivers normal replies + Pub/Sub pushes!)
        for (idx, slot) in self.peers.iter().enumerate() {
            let mut closed_now = false;
            if let Some(c) = server.client_mut(slot.client_id) {
                if !c.tx_buf.is_empty() {
                    match self.client.send_nb(slot.sock_id, &c.tx_buf) {
                        Ok(n) if n > 0 => {
                            c.tx_buf.drain(..n);
                            self.total_bytes_tx += n as u64;
                        }
                        Ok(_) => {}
                        Err(_) => {
                            c.closed = true;
                        }
                    }
                }
                if c.closed && c.tx_buf.is_empty() {
                    closed_now = true;
                }
            } else {
                closed_now = true;
            }
            if closed_now {
                to_close.push(idx);
            }
        }

        // 4. Clean up closed TCP clients
        to_close.sort_unstable();
        to_close.dedup();
        for idx in to_close.into_iter().rev() {
            let slot = self.peers.remove(idx);
            self.client.close(slot.sock_id);
            server.close_client(slot.client_id);
        }

        logs
    }

    pub fn stop(mut self, server: &mut RedisServer) {
        for slot in self.peers.drain(..) {
            self.client.close(slot.sock_id);
            server.close_client(slot.client_id);
        }
        self.client.close(self.listener_id);
    }
}

/// Bare-metal RESP2/RESP3 TCP client (`keyflux client --port 6379 "<CMD>"`).
pub fn run_redis_tcp_cmd(
    ip: [u8; 4],
    port: u16,
    use_resp3: bool,
    argv: &[Vec<u8>],
) -> Result<RespValue, String> {
    let client = NetClient::connect().map_err(|e| format!("netsrv connect failed: {e}"))?;
    let sock = client.tcp_connect(ip, port).map_err(|e| {
        format!(
            "tcp_connect({}.{}.{}.{}:{port}) failed: {e}",
            ip[0], ip[1], ip[2], ip[3]
        )
    })?;

    let res = (|| -> Result<RespValue, String> {
        let mut rx = Vec::new();
        if use_resp3 {
            let hello = encode_command_vecs(&[b"HELLO".to_vec(), b"3".to_vec()]);
            client
                .send_all(sock, &hello)
                .map_err(|e| format!("send HELLO 3 failed: {e}"))?;
            let _ = recv_resp_blocking(&client, sock, &mut rx, 500)?;
        }
        let wire = encode_command_vecs(argv);
        client
            .send_all(sock, &wire)
            .map_err(|e| format!("send command failed: {e}"))?;
        recv_resp_blocking(&client, sock, &mut rx, 800)
    })();
    client.close(sock);
    res
}

fn recv_resp_blocking(
    client: &NetClient,
    sock: u32,
    buf: &mut Vec<u8>,
    timeout_ticks: u64,
) -> Result<RespValue, String> {
    let deadline = syscall::ticks().saturating_add(timeout_ticks.max(20));
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(val) = pop_resp_value(buf)? {
            return Ok(val);
        }
        if syscall::ticks() >= deadline {
            return Err(String::from("TCP read timeout"));
        }
        match client.recv(sock, &mut chunk, true) {
            Ok(Some(0)) => return Err(String::from("Connection closed by peer")),
            Ok(Some(n)) => buf.extend_from_slice(&chunk[..n]),
            Ok(None) => {
                let _ = syscall::sleep_ticks(1);
            }
            Err(e) => return Err(format!("TCP recv failed: {e}")),
        }
    }
}
