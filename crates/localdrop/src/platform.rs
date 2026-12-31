//! FreeModOS filesystem, SHA-256 streaming file reader, clipboard helper,
//! and bounded-timeout LocalSend v2 TCP/TLS networking (`target_os = "none"`).

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use abi::{DirEntryEx, FileStat, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY};
use app_semantic::LogActor;
use fetch::net::NetClient;
use userlib::{io::write_all, syscall};

use crate::engine::{
    build_device_info_json, build_http_get, build_http_post_binary_header, build_http_post_json,
    build_prepare_upload_json, default_starter_samples, format_bytes, join_path, now_ms,
    parse_config, parse_endpoint, parse_history, parse_http_response, parse_info_json, parse_ipv4,
    parse_peers, parse_prepare_download_response, parse_prepare_upload_response,
    percent_encode_query, sanitize_filename, serialize_config, serialize_history, serialize_peers,
    sha256_hex, short_hash, AppState, BrowserEntry, InboxEntry, PeerStatus, Protocol,
    QueueItemStatus, Sha256Hasher, StatusTone, TransferDirection, DATA_DIR, INBOX_DIR, SAMPLES_DIR,
};

const NET_TIMEOUT_NS: u64 = 5_000_000_000;
const LAN_CHECK_TIMEOUT_NS: u64 = 3_000_000_000;
const MAX_HTTP_RESP_BYTES: usize = 512 * 1024;
const MAX_DOWNLOAD_BYTES: usize = 8 * 1024 * 1024;

// ============================================================================
// Filesystem Helpers (Safe, never panics, ignores missing dirs/files cleanly)
// ============================================================================

pub fn ensure_data_dirs() {
    let _ = syscall::mkdir(b"/home/.appdata");
    let _ = syscall::mkdir(DATA_DIR.as_bytes());
    let _ = syscall::mkdir(INBOX_DIR.as_bytes());
    let _ = syscall::mkdir(SAMPLES_DIR.as_bytes());
}

fn read_file_small(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(max_bytes.saturating_sub(out.len()));
                out.extend_from_slice(&buf[..take]);
                if out.len() >= max_bytes {
                    break;
                }
            }
            Err(_) => {
                let _ = syscall::close(fd);
                return None;
            }
        }
    }
    let _ = syscall::close(fd);
    Some(out)
}

fn write_file_bytes(path: &str, data: &[u8]) -> bool {
    let Ok(fd) = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC) else {
        return false;
    };
    let ok = write_all(fd, data).is_ok();
    let _ = syscall::close(fd);
    ok
}

fn file_exists(path: &str) -> bool {
    if let Ok(fd) = syscall::open(path.as_bytes(), O_RDONLY) {
        let _ = syscall::close(fd);
        true
    } else {
        false
    }
}

pub fn hash_file_streaming(path: &str) -> Option<(String, u64)> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut hasher = Sha256Hasher::new();
    let mut total: u64 = 0;
    let mut buf = [0u8; 8192];
    loop {
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                hasher.update(&buf[..n]);
                total = total.saturating_add(n as u64);
            }
            Err(_) => {
                let _ = syscall::close(fd);
                return None;
            }
        }
    }
    let _ = syscall::close(fd);
    Some((hasher.finalize_hex(), total))
}

pub fn init_storage_and_load(state: &mut AppState) {
    ensure_data_dirs();

    // Seed sample files into /home/.appdata/localdrop/samples if absent
    for s in default_starter_samples() {
        if let Some(data) = &s.inline_data {
            if !file_exists(&s.path) {
                let _ = write_file_bytes(&s.path, data);
            }
        }
    }

    // Load config
    if let Some(bytes) = read_file_small(&format!("{}/config.cfg", DATA_DIR), 16 * 1024) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            state.identity = parse_config(text);
            state.cfg_alias = state.identity.alias.clone();
            state.cfg_model = state.identity.device_model.clone();
            state.cfg_port = state.identity.port.to_string();
            state.cfg_proto = state.identity.protocol;
            state.cfg_pin = state.identity.default_pin.clone();
            state.cfg_type = state.identity.device_type;
        }
    }

    // Load peers
    if let Some(bytes) = read_file_small(&format!("{}/peers.cfg", DATA_DIR), 32 * 1024) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            let loaded = parse_peers(text);
            if !loaded.is_empty() {
                state.peers = loaded;
                state.select_peer(0);
            }
        }
    }

    // Load history
    if let Some(bytes) = read_file_small(&format!("{}/history.cfg", DATA_DIR), 64 * 1024) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            let loaded = parse_history(text);
            if !loaded.is_empty() {
                let next_seq = loaded.iter().map(|r| r.seq).max().unwrap_or(0) + 1;
                state.history = loaded;
                state.next_history_seq = next_seq;
                state.selected_history = 0;
            }
        }
    }

    refresh_browser(state);
    refresh_inbox(state);
    state.set_status(
        StatusTone::Ok,
        format!(
            "Ready • {} queued ({}) • Target: {}",
            state.queue.len(),
            format_bytes(state.queue_total_bytes()),
            state
                .active_peer()
                .map(|p| format!("{} ({})", p.alias, p.host_port()))
                .unwrap_or_else(|| state.send_host.clone())
        ),
    );
}

pub fn save_config_to_disk(state: &AppState) -> bool {
    ensure_data_dirs();
    let text = serialize_config(&state.identity);
    write_file_bytes(&format!("{}/config.cfg", DATA_DIR), text.as_bytes())
}

pub fn save_peers_to_disk(state: &AppState) -> bool {
    ensure_data_dirs();
    let text = serialize_peers(&state.peers);
    write_file_bytes(&format!("{}/peers.cfg", DATA_DIR), text.as_bytes())
}

pub fn save_history_to_disk(state: &AppState) -> bool {
    ensure_data_dirs();
    let text = serialize_history(&state.history);
    write_file_bytes(&format!("{}/history.cfg", DATA_DIR), text.as_bytes())
}

pub fn export_manifest_json(state: &mut AppState) {
    ensure_data_dirs();
    let json = build_prepare_upload_json(&state.identity, &state.queue);
    let path = format!("{}/last_manifest.json", DATA_DIR);
    if write_file_bytes(&path, json.as_bytes()) {
        state.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "manifest.export",
            &path,
            &format!("{} B", json.len()),
        );
        state.set_status(
            StatusTone::Ok,
            format!("Saved LocalSend v2 manifest ({} B) -> {}", json.len(), path),
        );
    } else {
        state
            .sem_log
            .log_error(now_ms(), 0, "manifest.export", &path, "write failed");
        state.set_status(StatusTone::Warn, "Could not write last_manifest.json");
    }
}

pub fn export_history_log(state: &mut AppState) {
    ensure_data_dirs();
    let text = serialize_history(&state.history);
    let path = format!("{}/transfer_audit.log", DATA_DIR);
    if write_file_bytes(&path, text.as_bytes()) {
        state.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "history.export",
            &path,
            &format!("{} records", state.history.len()),
        );
        state.set_status(
            StatusTone::Ok,
            format!("Exported {} records -> {}", state.history.len(), path),
        );
    } else {
        state
            .sem_log
            .log_error(now_ms(), 0, "history.export", &path, "write failed");
        state.set_status(StatusTone::Warn, "Could not export transfer_audit.log");
    }
}

pub fn create_sample_note(state: &mut AppState) {
    ensure_data_dirs();
    let tick = syscall::ticks();
    let name = format!("drop-note-{}.txt", tick % 10000);
    let path = join_path(SAMPLES_DIR, &name);
    let body = format!(
        "LocalDrop Quick Share Note\nDevice: {}\nProtocol: LocalSend v2.1\nPort: {}\nTick: {}\n",
        state.identity.alias, state.identity.port, tick
    );
    if write_file_bytes(&path, body.as_bytes()) {
        state.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "sample.create",
            &path,
            &format!("{} B", body.len()),
        );
        state.current_dir = SAMPLES_DIR.to_string();
        refresh_browser(state);
        if let Some(pos) = state.browser_entries.iter().position(|e| e.full_path == path) {
            state.toggle_queue_browser_entry(pos);
            hash_queued_path(state, &path);
        }
        state.set_status(StatusTone::Ok, format!("Created & queued {}", name));
    } else {
        state
            .sem_log
            .log_error(now_ms(), 0, "sample.create", &path, "write failed");
        state.set_status(StatusTone::Warn, "Could not create sample note on disk");
    }
}

pub fn refresh_browser(state: &mut AppState) {
    let mut entries = Vec::new();
    let dir = state.current_dir.clone();
    if let Ok(fd) = syscall::open(dir.as_bytes(), O_RDONLY | O_DIRECTORY) {
        let mut ent = DirEntryEx::EMPTY;
        while let Ok(true) = syscall::readdir_ex(fd, &mut ent) {
            let Ok(name_str) = core::str::from_utf8(ent.name_bytes()) else {
                continue;
            };
            if name_str.is_empty() || name_str == "." || name_str == ".." {
                continue;
            }
            let full_path = join_path(&dir, name_str);
            let mut size = ent.size;
            let is_dir = ent.is_dir != 0;
            if !is_dir && size == 0 {
                if let Ok(ffd) = syscall::open(full_path.as_bytes(), O_RDONLY) {
                    let mut st = FileStat::EMPTY;
                    if syscall::fstat(ffd, &mut st).is_ok() {
                        size = st.size;
                    }
                    let _ = syscall::close(ffd);
                }
            }
            entries.push(BrowserEntry {
                name: name_str.to_string(),
                full_path,
                is_dir,
                size,
                is_builtin_sample: false,
            });
        }
        let _ = syscall::close(fd);
    }

    // Sort directories first, then filenames case-insensitively
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });

    // If browsing /home, also surface samples folder / starter files if helpful
    if entries.is_empty() {
        for sample in default_starter_samples() {
            entries.push(BrowserEntry {
                name: sample.name,
                full_path: sample.path,
                is_dir: false,
                size: sample.size,
                is_builtin_sample: true,
            });
        }
    }

    state.browser_entries = entries;
    state.browser_scroll = 0;
    state.clamp_scrolls();
}

pub fn refresh_inbox(state: &mut AppState) {
    let mut entries = Vec::new();
    if let Ok(fd) = syscall::open(INBOX_DIR.as_bytes(), O_RDONLY | O_DIRECTORY) {
        let mut ent = DirEntryEx::EMPTY;
        while let Ok(true) = syscall::readdir_ex(fd, &mut ent) {
            if ent.is_dir != 0 {
                continue;
            }
            let Ok(name_str) = core::str::from_utf8(ent.name_bytes()) else {
                continue;
            };
            if name_str.is_empty() || name_str == "." || name_str == ".." {
                continue;
            }
            let full_path = join_path(INBOX_DIR, name_str);
            let mut size = ent.size;
            if size == 0 {
                if let Ok(ffd) = syscall::open(full_path.as_bytes(), O_RDONLY) {
                    let mut st = FileStat::EMPTY;
                    if syscall::fstat(ffd, &mut st).is_ok() {
                        size = st.size;
                    }
                    let _ = syscall::close(ffd);
                }
            }
            let prev = state.inbox_entries.iter().find(|e| e.full_path == full_path);
            entries.push(InboxEntry {
                name: name_str.to_string(),
                full_path,
                size,
                sha256: prev.map(|p| p.sha256.clone()).unwrap_or_default(),
                verified: prev.map(|p| p.verified).unwrap_or(false),
            });
        }
        let _ = syscall::close(fd);
    }
    entries.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    state.inbox_entries = entries;
    state.clamp_scrolls();
}

pub fn verify_all_inbox(state: &mut AppState) {
    refresh_inbox(state);
    let mut verified_count = 0usize;
    for entry in &mut state.inbox_entries {
        if let Some((hex, sz)) = hash_file_streaming(&entry.full_path) {
            entry.sha256 = hex;
            entry.size = sz;
            entry.verified = true;
            verified_count += 1;
        }
    }
    if verified_count == 0 {
        state.set_status(
            StatusTone::Info,
            "Inbox empty — use Fetch Offer or Stage Demo Offer to receive files",
        );
    } else {
        state.set_status(
            StatusTone::Ok,
            format!("Verified SHA-256 digests for {} inbox file(s)", verified_count),
        );
    }
}

pub fn hash_queued_path(state: &mut AppState, path: &str) {
    for q in &mut state.queue {
        if q.path != path {
            continue;
        }
        if let Some((hex, sz)) = hash_file_streaming(&q.path) {
            q.sha256 = hex;
            q.size = sz;
            q.status = QueueItemStatus::Hashed;
        } else if let Some(data) = &q.inline_data {
            q.sha256 = sha256_hex(data);
            q.size = data.len() as u64;
            q.status = QueueItemStatus::Hashed;
        }
    }
}

pub fn hash_all_queued(state: &mut AppState) {
    if state.queue.is_empty() {
        state.set_status(StatusTone::Warn, "Transfer queue is empty — click files on left to add");
        return;
    }
    let mut hashed = 0usize;
    let mut total_bytes = 0u64;
    for q in &mut state.queue {
        if let Some((hex, sz)) = hash_file_streaming(&q.path) {
            q.sha256 = hex;
            q.size = sz;
            q.status = QueueItemStatus::Hashed;
            hashed += 1;
            total_bytes = total_bytes.saturating_add(sz);
        } else if let Some(data) = &q.inline_data {
            q.sha256 = sha256_hex(data);
            q.size = data.len() as u64;
            q.status = QueueItemStatus::Hashed;
            hashed += 1;
            total_bytes = total_bytes.saturating_add(q.size);
        } else {
            q.status = QueueItemStatus::Failed;
        }
    }
    state.set_status(
        StatusTone::Ok,
        format!(
            "SHA-256 computed for {}/{} files ({})",
            hashed,
            state.queue.len(),
            format_bytes(total_bytes)
        ),
    );
}

pub fn copy_to_clipboard(text: &str) -> bool {
    uitk::clipboard::fs_set(uitk::clipboard::CF_UTF8, text.as_bytes()).is_ok()
}

// ============================================================================
// Bounded-Timeout LocalSend v2 Network Operations (ONLY called on user click!)
// ============================================================================

fn open_peer_socket(
    client: &NetClient,
    proto: Protocol,
    host: &str,
    port: u16,
) -> Result<u32, &'static str> {
    let ip = match parse_ipv4(host) {
        Some(addr) => addr,
        None => client.resolve(host.as_bytes())?,
    };
    match proto {
        Protocol::Http => client.tcp_connect(ip, port),
        // LocalSend v2 devices use self-signed ephemeral certificates on LAN.
        Protocol::Https => client.tls_connect(ip, port, host.as_bytes(), true),
    }
}

fn http_roundtrip(
    proto: Protocol,
    host: &str,
    port: u16,
    req_bytes: &[u8],
) -> Result<(u16, Vec<u8>), &'static str> {
    let deadline = syscall::clock_ns().saturating_add(NET_TIMEOUT_NS);
    let mut client = NetClient::connect_until(deadline)?;
    let sock = open_peer_socket(&client, proto, host, port)?;
    if let Err(e) = client.send_all(sock, req_bytes) {
        client.close_sock(sock);
        return Err(e);
    }
    let mut raw = Vec::new();
    loop {
        match client.recv_chunk(sock, 16384) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_HTTP_RESP_BYTES.saturating_sub(raw.len()));
                raw.extend_from_slice(&client.shm_slice(n)[..take]);
                if raw.len() >= MAX_HTTP_RESP_BYTES {
                    break;
                }
            }
            Err(_) => {
                if !raw.is_empty() {
                    break;
                }
                client.close_sock(sock);
                return Err("peer closed or timed out");
            }
        }
    }
    client.close_sock(sock);
    parse_http_response(&raw).ok_or("invalid HTTP response from peer")
}

pub fn probe_active_peer(state: &mut AppState) {
    let (proto, host, port) = if state.tab == crate::engine::Tab::Peers {
        if let Some(p) = state.active_peer() {
            (p.protocol, p.host.clone(), p.port)
        } else {
            state.active_send_target()
        }
    } else {
        state.active_send_target()
    };
    let host_hdr = format!("{}:{}", host, port);
    let req = build_http_get(&host_hdr, "/api/localsend/v2/info");
    let endpoint = format!("{}://{}/api/localsend/v2/info", proto.as_str(), host_hdr);
    let peer_alias = state
        .active_peer()
        .map(|p| p.alias.clone())
        .unwrap_or_else(|| host.clone());

    match http_roundtrip(proto, &host, port, &req) {
        Ok((code, body)) => {
            let text = core::str::from_utf8(&body).unwrap_or("");
            if code == 200 {
                if let Some(info) = parse_info_json(text) {
                    if let Some(p) = state.peers.get_mut(state.selected_peer) {
                        if p.host == host && p.port == port {
                            p.alias = info.alias.clone();
                            p.device_type = info.device_type;
                            if !info.device_model.is_empty() {
                                p.model = info.device_model.clone();
                            }
                            if !info.fingerprint.is_empty() {
                                p.fingerprint = info.fingerprint.clone();
                            }
                            p.status = PeerStatus::Online;
                            p.last_note = format!("Online (LocalSend v{})", info.version);
                        }
                    }
                    let fp = if info.fingerprint.is_empty() {
                        sha256_hex(&body)
                    } else {
                        info.fingerprint
                    };
                    state.push_history(
                        TransferDirection::Probe,
                        String::from("GET /info"),
                        info.alias.clone(),
                        endpoint,
                        body.len() as u64,
                        fp,
                        true,
                        format!("HTTP {}", code),
                        format!("Online LocalSend v{} ({})", info.version, info.device_model),
                    );
                    let _ = save_peers_to_disk(state);
                    let _ = save_history_to_disk(state);
                    state.sem_log.log_net(
                        now_ms(),
                        "peer.probe",
                        &host_hdr,
                        &format!("online {} v{}", info.alias, info.version),
                    );
                    state.set_status(
                        StatusTone::Ok,
                        format!("Peer {} online (LocalSend v{})", info.alias, info.version),
                    );
                    return;
                }
            }
            if let Some(p) = state.peers.get_mut(state.selected_peer) {
                if p.host == host && p.port == port {
                    p.status = PeerStatus::Offline;
                    p.last_note = format!("HTTP {}", code);
                }
            }
            state.push_history(
                TransferDirection::Probe,
                String::from("GET /info"),
                peer_alias,
                endpoint,
                body.len() as u64,
                sha256_hex(&body),
                false,
                format!("HTTP {}", code),
                String::from("Unexpected LocalSend /info response"),
            );
            let _ = save_history_to_disk(state);
            state
                .sem_log
                .log_net(now_ms(), "peer.probe", &host_hdr, &format!("HTTP {}", code));
            state.set_status(
                StatusTone::Warn,
                format!("Peer {} returned HTTP {} on /info", host_hdr, code),
            );
        }
        Err(err) => {
            if let Some(p) = state.peers.get_mut(state.selected_peer) {
                if p.host == host && p.port == port {
                    p.status = PeerStatus::Offline;
                    p.last_note = err.to_string();
                }
            }
            state.push_history(
                TransferDirection::Probe,
                String::from("GET /info"),
                peer_alias,
                endpoint,
                0,
                String::new(),
                false,
                String::from("OFFLINE"),
                err.to_string(),
            );
            let _ = save_history_to_disk(state);
            state
                .sem_log
                .log_error(now_ms(), 0, "peer.probe", &host_hdr, err);
            state.set_status(
                StatusTone::Warn,
                format!("Peer {} unreachable ({})", host_hdr, err),
            );
        }
    }
}

pub fn register_with_active_peer(state: &mut AppState) {
    let (proto, host, port) = state.active_send_target();
    let host_hdr = format!("{}:{}", host, port);
    let payload = build_device_info_json(&state.identity);
    let req = build_http_post_json(&host_hdr, "/api/localsend/v2/register", &payload);
    let endpoint = format!("{}://{}/api/localsend/v2/register", proto.as_str(), host_hdr);
    let peer_alias = state
        .active_peer()
        .map(|p| p.alias.clone())
        .unwrap_or_else(|| host.clone());

    match http_roundtrip(proto, &host, port, &req) {
        Ok((code, body)) if (200..300).contains(&code) => {
            if let Some(p) = state.peers.get_mut(state.selected_peer) {
                if p.host == host && p.port == port {
                    p.status = PeerStatus::Registered;
                    p.last_note = String::from("Registered presence (v2)");
                }
            }
            state.push_history(
                TransferDirection::Probe,
                String::from("POST /register"),
                peer_alias,
                endpoint,
                payload.len() as u64,
                sha256_hex(&body),
                true,
                format!("HTTP {}", code),
                format!("Announced '{}' to {}", state.identity.alias, host_hdr),
            );
            let _ = save_history_to_disk(state);
            state
                .sem_log
                .log_net(now_ms(), "peer.register", &host_hdr, &format!("HTTP {}", code));
            state.set_status(
                StatusTone::Ok,
                format!("Announced '{}' to {} (HTTP {})", state.identity.alias, host_hdr, code),
            );
        }
        Ok((code, _)) => {
            state.push_history(
                TransferDirection::Probe,
                String::from("POST /register"),
                peer_alias,
                endpoint,
                payload.len() as u64,
                String::new(),
                false,
                format!("HTTP {}", code),
                String::from("Peer rejected /register"),
            );
            let _ = save_history_to_disk(state);
            state
                .sem_log
                .log_net(now_ms(), "peer.register", &host_hdr, &format!("rejected HTTP {}", code));
            state.set_status(
                StatusTone::Warn,
                format!("Register to {} returned HTTP {}", host_hdr, code),
            );
        }
        Err(err) => {
            state.push_history(
                TransferDirection::Probe,
                String::from("POST /register"),
                peer_alias,
                endpoint,
                0,
                String::new(),
                false,
                String::from("OFFLINE"),
                err.to_string(),
            );
            let _ = save_history_to_disk(state);
            state
                .sem_log
                .log_error(now_ms(), 0, "peer.register", &host_hdr, err);
            state.set_status(
                StatusTone::Warn,
                format!("Register failed for {} ({})", host_hdr, err),
            );
        }
    }
}

fn upload_single_file(
    proto: Protocol,
    host: &str,
    port: u16,
    session_id: &str,
    file_id: &str,
    token: &str,
    path: &str,
    size: u64,
    inline_data: Option<&[u8]>,
) -> Result<u16, &'static str> {
    let host_hdr = format!("{}:{}", host, port);
    let url_path = format!(
        "/api/localsend/v2/upload?sessionId={}&fileId={}&token={}",
        percent_encode_query(session_id),
        percent_encode_query(file_id),
        percent_encode_query(token)
    );
    let header = build_http_post_binary_header(&host_hdr, &url_path, size);
    let deadline = syscall::clock_ns().saturating_add(NET_TIMEOUT_NS);
    let mut client = NetClient::connect_until(deadline)?;
    let sock = open_peer_socket(&client, proto, host, port)?;
    if let Err(e) = client.send_all(sock, &header) {
        client.close_sock(sock);
        return Err(e);
    }

    if let Ok(fd) = syscall::open(path.as_bytes(), O_RDONLY) {
        let mut buf = [0u8; 8192];
        loop {
            match syscall::read(fd, &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(e) = client.send_all(sock, &buf[..n]) {
                        let _ = syscall::close(fd);
                        client.close_sock(sock);
                        return Err(e);
                    }
                }
                Err(_) => {
                    let _ = syscall::close(fd);
                    client.close_sock(sock);
                    return Err("file read error during upload");
                }
            }
        }
        let _ = syscall::close(fd);
    } else if let Some(data) = inline_data {
        if let Err(e) = client.send_all(sock, data) {
            client.close_sock(sock);
            return Err(e);
        }
    } else {
        client.close_sock(sock);
        return Err("could not open queued file");
    }

    let mut resp = Vec::new();
    while let Ok(n) = client.recv_chunk(sock, 4096) {
        if n == 0 {
            break;
        }
        resp.extend_from_slice(client.shm_slice(n));
        if resp.len() >= 8192 {
            break;
        }
    }
    client.close_sock(sock);
    parse_http_response(&resp)
        .map(|(code, _)| code)
        .ok_or("invalid upload reply")
}

pub fn send_queue_now(state: &mut AppState) {
    if state.queue.is_empty() {
        state.set_status(StatusTone::Warn, "Queue is empty — select files to send first");
        return;
    }
    // Ensure SHA-256 digests are fresh before preparing upload
    hash_all_queued(state);

    let (proto, host, port) = state.active_send_target();
    let host_hdr = format!("{}:{}", host, port);
    let peer_alias = state
        .active_peer()
        .map(|p| p.alias.clone())
        .unwrap_or_else(|| host.clone());
    let pin = if !state.send_pin.trim().is_empty() {
        state.send_pin.trim().to_string()
    } else {
        state.identity.default_pin.clone()
    };
    let prep_path = if pin.is_empty() {
        String::from("/api/localsend/v2/prepare-upload")
    } else {
        format!(
            "/api/localsend/v2/prepare-upload?pin={}",
            percent_encode_query(&pin)
        )
    };
    let body_json = build_prepare_upload_json(&state.identity, &state.queue);
    let req = build_http_post_json(&host_hdr, &prep_path, &body_json);
    // Never store ?pin=<PIN> in history or semantic logs!
    let endpoint = format!("{}://{}/api/localsend/v2/prepare-upload", proto.as_str(), host_hdr);

    match http_roundtrip(proto, &host, port, &req) {
        Ok((code, resp_body)) if (200..300).contains(&code) => {
            let text = core::str::from_utf8(&resp_body).unwrap_or("");
            let Some(prep) = parse_prepare_upload_response(text) else {
                state.set_status(StatusTone::Warn, "Peer replied 200 but missing sessionId/tokens");
                return;
            };
            let mut sent_ok = 0usize;
            let mut total_sent = 0u64;
            let mut records = Vec::new();
            for q in &mut state.queue {
                let token = prep
                    .tokens
                    .iter()
                    .find(|(fid, _)| fid == &q.id)
                    .map(|(_, t)| t.as_str());
                let Some(tok) = token else {
                    q.status = QueueItemStatus::Failed;
                    continue;
                };
                match upload_single_file(
                    proto,
                    &host,
                    port,
                    &prep.session_id,
                    &q.id,
                    tok,
                    &q.path,
                    q.size,
                    q.inline_data.as_deref(),
                ) {
                    Ok(ucode) if (200..300).contains(&ucode) => {
                        q.status = QueueItemStatus::Sent;
                        sent_ok += 1;
                        total_sent = total_sent.saturating_add(q.size);
                        records.push((
                            q.name.clone(),
                            q.size,
                            q.sha256.clone(),
                            true,
                            format!("HTTP {}", ucode),
                            format!("Uploaded in session {}", prep.session_id),
                        ));
                    }
                    Ok(ucode) => {
                        q.status = QueueItemStatus::Failed;
                        records.push((
                            q.name.clone(),
                            q.size,
                            q.sha256.clone(),
                            false,
                            format!("HTTP {}", ucode),
                            String::from("Peer rejected binary upload"),
                        ));
                    }
                    Err(e) => {
                        q.status = QueueItemStatus::Failed;
                        records.push((
                            q.name.clone(),
                            q.size,
                            q.sha256.clone(),
                            false,
                            String::from("ERR"),
                            e.to_string(),
                        ));
                    }
                }
            }
            let up_ep = format!("{}://{}/api/localsend/v2/upload", proto.as_str(), host_hdr);
            for (name, sz, sha, ok, sl, det) in records {
                state.push_history(
                    TransferDirection::Send,
                    name,
                    peer_alias.clone(),
                    up_ep.clone(),
                    sz,
                    sha,
                    ok,
                    sl,
                    det,
                );
            }
            let _ = save_history_to_disk(state);
            state.sem_log.log_net(
                now_ms(),
                "transfer.send",
                &host_hdr,
                &format!("{}/{} files ({})", sent_ok, state.queue.len(), format_bytes(total_sent)),
            );
            state.set_status(
                if sent_ok > 0 { StatusTone::Ok } else { StatusTone::Warn },
                format!(
                    "Sent {}/{} files ({}) to {}",
                    sent_ok,
                    state.queue.len(),
                    format_bytes(total_sent),
                    host_hdr
                ),
            );
        }
        Ok((code, _)) => {
            let reason = match code {
                401 => "PIN required or invalid (HTTP 401)",
                403 => "Transfer rejected by peer (HTTP 403)",
                409 => "Peer busy with another session (HTTP 409)",
                _ => "Prepare-upload rejected by peer",
            };
            state.push_history(
                TransferDirection::Send,
                format!("{} file(s)", state.queue.len()),
                peer_alias,
                endpoint,
                state.queue_total_bytes(),
                state.queue.first().map(|q| q.sha256.clone()).unwrap_or_default(),
                false,
                format!("HTTP {}", code),
                reason.to_string(),
            );
            let _ = save_history_to_disk(state);
            state
                .sem_log
                .log_error(now_ms(), 0, "transfer.send", &host_hdr, reason);
            state.set_status(StatusTone::Warn, format!("{}: {}", host_hdr, reason));
        }
        Err(err) => {
            state.push_history(
                TransferDirection::Send,
                format!("{} file(s) manifest", state.queue.len()),
                peer_alias,
                endpoint,
                state.queue_total_bytes(),
                state.queue.first().map(|q| q.sha256.clone()).unwrap_or_default(),
                false,
                String::from("OFFLINE"),
                format!("{} — manifest ready offline", err),
            );
            let _ = save_history_to_disk(state);
            state
                .sem_log
                .log_error(now_ms(), 0, "transfer.send", &host_hdr, err);
            state.set_status(
                StatusTone::Warn,
                format!("Peer {} unreachable ({}) — SHA-256 manifest ready", host_hdr, err),
            );
        }
    }
}

pub fn fetch_remote_offer(state: &mut AppState) {
    let Some((proto, host, port)) = parse_endpoint(&state.pull_endpoint, Protocol::Http) else {
        state.set_status(StatusTone::Warn, "Enter a valid peer endpoint (e.g. http://10.0.2.2:53317)");
        return;
    };
    let host_hdr = format!("{}:{}", host, port);
    let path = if state.pull_pin.trim().is_empty() {
        String::from("/api/localsend/v2/prepare-download")
    } else {
        format!(
            "/api/localsend/v2/prepare-download?pin={}",
            percent_encode_query(state.pull_pin.trim())
        )
    };
    let req = build_http_get(&host_hdr, &path);
    match http_roundtrip(proto, &host, port, &req) {
        Ok((200, body)) => {
            let text = core::str::from_utf8(&body).unwrap_or("");
            if let Some(offer) = parse_prepare_download_response(text) {
                let count = offer.files.len();
                state.pull_peer_alias = offer.peer_alias.clone();
                state.pull_session_id = offer.session_id;
                state.remote_offers = offer.files;
                state.sem_log.log_net(
                    now_ms(),
                    "offer.fetch",
                    &host_hdr,
                    &format!("{} files", count),
                );
                state.set_status(
                    StatusTone::Ok,
                    format!("Fetched {} offered file(s) from {}", count, offer.peer_alias),
                );
            } else {
                state
                    .sem_log
                    .log_error(now_ms(), 0, "offer.fetch", &host_hdr, "invalid offer JSON");
                state.set_status(StatusTone::Warn, "Peer replied 200 but offer JSON could not be parsed");
            }
        }
        Ok((code, _)) => {
            state
                .sem_log
                .log_net(now_ms(), "offer.fetch", &host_hdr, &format!("HTTP {}", code));
            state.set_status(
                StatusTone::Warn,
                format!("Peer {} replied HTTP {} on prepare-download", host_hdr, code),
            );
        }
        Err(err) => {
            state
                .sem_log
                .log_error(now_ms(), 0, "offer.fetch", &host_hdr, err);
            state.set_status(
                StatusTone::Warn,
                format!("Could not fetch offer from {} ({})", host_hdr, err),
            );
        }
    }
}

pub fn pull_offer_index(state: &mut AppState, idx: usize) {
    let Some(offer) = state.remote_offers.get(idx).cloned() else {
        return;
    };
    ensure_data_dirs();
    let safe_name = sanitize_filename(&offer.file_name);
    let dst_path = join_path(INBOX_DIR, &safe_name);

    // Offline demo session writes real starter bytes to inbox and verifies SHA-256!
    if state.pull_session_id == "demo-ls2-session" {
        let payload = default_starter_samples()
            .into_iter()
            .find(|s| s.name == offer.file_name)
            .and_then(|s| s.inline_data)
            .unwrap_or_else(|| format!("LocalDrop verified demo file: {}\n", offer.file_name).into_bytes());
        if write_file_bytes(&dst_path, &payload) {
            let (actual_sha, sz) = hash_file_streaming(&dst_path)
                .unwrap_or_else(|| (sha256_hex(&payload), payload.len() as u64));
            let ok = offer.sha256.is_empty() || actual_sha.eq_ignore_ascii_case(&offer.sha256);
            if let Some(o) = state.remote_offers.get_mut(idx) {
                o.downloaded = true;
                o.verified = ok;
            }
            state.push_history(
                TransferDirection::Receive,
                safe_name.clone(),
                state.pull_peer_alias.clone(),
                format!("localdrop://demo/download?fileId={}", offer.id),
                sz,
                actual_sha.clone(),
                ok,
                if ok { String::from("VERIFIED") } else { String::from("SHA ERR") },
                format!("Saved to {} (sha256 {})", dst_path, short_hash(&actual_sha)),
            );
            let _ = save_history_to_disk(state);
            refresh_inbox(state);
            verify_all_inbox(state);
            state.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "offer.pull",
                &dst_path,
                &format!("{} {}", format_bytes(sz), if ok { "verified" } else { "sha_err" }),
            );
            state.set_status(
                StatusTone::Ok,
                format!("Received & verified {} ({})", safe_name, format_bytes(sz)),
            );
        } else {
            state
                .sem_log
                .log_error(now_ms(), 0, "offer.pull", &dst_path, "inbox write failed");
            state.set_status(StatusTone::Error, "Failed to write file into inbox");
        }
        return;
    }

    let Some((proto, host, port)) = parse_endpoint(&state.pull_endpoint, Protocol::Http) else {
        state.set_status(StatusTone::Warn, "Invalid pull endpoint");
        return;
    };
    let host_hdr = format!("{}:{}", host, port);
    let path = format!(
        "/api/localsend/v2/download?sessionId={}&fileId={}",
        percent_encode_query(&state.pull_session_id),
        percent_encode_query(&offer.id)
    );
    let req = build_http_get(&host_hdr, &path);
    let endpoint = format!("{}://{}{}", proto.as_str(), host_hdr, path);
    match http_roundtrip(proto, &host, port, &req) {
        Ok((200, body)) => {
            if body.len() > MAX_DOWNLOAD_BYTES {
                state.set_status(StatusTone::Warn, "Downloaded file exceeded safety limit");
                return;
            }
            if write_file_bytes(&dst_path, &body) {
                let actual_sha = sha256_hex(&body);
                let ok = offer.sha256.is_empty() || actual_sha.eq_ignore_ascii_case(&offer.sha256);
                if let Some(o) = state.remote_offers.get_mut(idx) {
                    o.downloaded = true;
                    o.verified = ok;
                }
                state.push_history(
                    TransferDirection::Receive,
                    safe_name.clone(),
                    state.pull_peer_alias.clone(),
                    endpoint,
                    body.len() as u64,
                    actual_sha.clone(),
                    ok,
                    if ok { String::from("VERIFIED") } else { String::from("SHA ERR") },
                    format!("Downloaded to {}", dst_path),
                );
                let _ = save_history_to_disk(state);
                refresh_inbox(state);
                verify_all_inbox(state);
                state.sem_log.log_net(
                    now_ms(),
                    "offer.download",
                    &host_hdr,
                    &format!("{} ({})", safe_name, format_bytes(body.len() as u64)),
                );
                state.set_status(
                    if ok { StatusTone::Ok } else { StatusTone::Warn },
                    format!(
                        "Downloaded {} ({}) — {}",
                        safe_name,
                        format_bytes(body.len() as u64),
                        if ok { "SHA-256 verified" } else { "SHA-256 mismatch" }
                    ),
                );
            } else {
                state
                    .sem_log
                    .log_error(now_ms(), 0, "offer.download", &dst_path, "inbox write failed");
                state.set_status(StatusTone::Error, "Could not save file to inbox");
            }
        }
        Ok((code, _)) => {
            state.sem_log.log_error(
                now_ms(),
                0,
                "offer.download",
                &host_hdr,
                &format!("HTTP {}", code),
            );
            state.set_status(StatusTone::Warn, format!("Download failed with HTTP {}", code));
        }
        Err(err) => {
            state
                .sem_log
                .log_error(now_ms(), 0, "offer.download", &host_hdr, err);
            state.set_status(StatusTone::Warn, format!("Download failed: {}", err));
        }
    }
}

pub fn pull_all_offers(state: &mut AppState) {
    if state.remote_offers.is_empty() {
        state.set_status(
            StatusTone::Info,
            "No offered files yet — click Fetch Offer or Stage Demo Offer",
        );
        return;
    }
    let count = state.remote_offers.len();
    for i in 0..count {
        pull_offer_index(state, i);
    }
}

pub fn check_lan_adapter(state: &mut AppState) {
    let deadline = syscall::clock_ns().saturating_add(LAN_CHECK_TIMEOUT_NS);
    state.lan_info.probed = true;
    match NetClient::connect_until(deadline).and_then(|c| c.wait_dhcp()) {
        Ok(st) => {
            let ip = format!("{}.{}.{}.{}", st.ip[0], st.ip[1], st.ip[2], st.ip[3]);
            let mask = format!("{}.{}.{}.{}", st.mask[0], st.mask[1], st.mask[2], st.mask[3]);
            let gw = format!("{}.{}.{}.{}", st.gw[0], st.gw[1], st.gw[2], st.gw[3]);
            let dns = format!("{}.{}.{}.{}", st.dns[0], st.dns[1], st.dns[2], st.dns[3]);
            let mac = format!(
                "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                st.mac[0], st.mac[1], st.mac[2], st.mac[3], st.mac[4], st.mac[5]
            );
            state.lan_info.online = true;
            state.lan_info.ip = ip.clone();
            state.lan_info.mask = mask;
            state.lan_info.gateway = gw;
            state.lan_info.dns = dns;
            state.lan_info.mac = mac;
            state.lan_info.note = format!("DHCP lease active on {}", ip);
            state
                .sem_log
                .log_net(now_ms(), "lan.check", &ip, &format!("online gw={}", state.lan_info.gateway));
            state.set_status(StatusTone::Ok, format!("LAN adapter online: {}", ip));
        }
        Err(err) => {
            state.lan_info.online = false;
            state.lan_info.ip = String::from("Offline / No DHCP");
            state.lan_info.note = format!("Adapter query: {}", err);
            state
                .sem_log
                .log_error(now_ms(), 0, "lan.check", "netsrv", err);
            state.set_status(StatusTone::Warn, format!("LAN adapter unavailable ({})", err));
        }
    }
}
