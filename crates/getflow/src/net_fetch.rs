//! Bounded on-demand HTTP/HTTPS downloader using `fetch::net::NetClient::connect_until`.
//! Invoked ONLY when the user explicitly triggers Fetch Live — never at startup!

#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use abi::{O_CREAT, O_TRUNC, O_WRONLY};
use fetch::http::{parse_response_head, parse_url, resolve_redirect, ChunkedDecoder};
use fetch::net::NetClient;
use userlib::{io, syscall};

use crate::engine::{
    format_bytes, parse_ipv4_literal, sanitize_filename, HttpFetchOutcome, Sha256, DOWNLOADS_DIR,
};
use crate::storage;

const FETCH_TIMEOUT_NS: u64 = 5_000_000_000; // Strict 5-second total budget
const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_DOWNLOAD_BYTES: u64 = 4 * 1024 * 1024; // 4 MiB safety cap for interactive UI fetch
const MAX_REDIRECTS: usize = 5;

fn elapsed_ms(start_ns: u64) -> u64 {
    syscall::clock_ns().saturating_sub(start_ns) / 1_000_000
}

fn fail_outcome(
    summary: String,
    http_status: u16,
    start_ns: u64,
    mut trace_lines: Vec<String>,
) -> HttpFetchOutcome {
    let ms = elapsed_ms(start_ns);
    trace_lines.push(format!("[{ms}ms] Error: {summary}"));
    HttpFetchOutcome {
        ok: false,
        http_status,
        bytes_received: 0,
        content_length: None,
        elapsed_ms: ms,
        sha256_hex: String::new(),
        saved_path: String::new(),
        saved_on_disk: false,
        summary,
        trace_lines,
    }
}

pub fn fetch_url_bounded(raw_url: &str, filename: &str) -> HttpFetchOutcome {
    let start_ns = syscall::clock_ns();
    let deadline_ns = start_ns.saturating_add(FETCH_TIMEOUT_NS);
    let mut trace = vec![format!("[live] Requesting {raw_url} (5s timeout)")];

    let Some(mut parsed) = parse_url(raw_url.as_bytes()) else {
        return fail_outcome(
            String::from("Invalid URL (must start with http:// or https://)"),
            0,
            start_ns,
            trace,
        );
    };

    let mut cli = match NetClient::connect_until(deadline_ns) {
        Ok(c) => c,
        Err(e) => {
            return fail_outcome(
                format!("Network unavailable ({e}) — offline mode active"),
                0,
                start_ns,
                trace,
            );
        }
    };

    let safe_name = sanitize_filename(filename);
    let save_path = format!("{DOWNLOADS_DIR}/{safe_name}");

    for hop in 0..=MAX_REDIRECTS {
        let host_str = String::from_utf8_lossy(&parsed.host).into_owned();
        let path_str = String::from_utf8_lossy(&parsed.path).into_owned();

        let ip = if let Some(ip4) = parse_ipv4_literal(&host_str) {
            ip4
        } else {
            match cli.resolve(&parsed.host) {
                Ok(ip) => {
                    trace.push(format!(
                        "[dns] {host_str} -> {}.{}.{}.{}",
                        ip[0], ip[1], ip[2], ip[3]
                    ));
                    ip
                }
                Err(e) => {
                    return fail_outcome(
                        format!("DNS lookup failed for {host_str}: {e}"),
                        0,
                        start_ns,
                        trace,
                    );
                }
            }
        };

        let sock = if parsed.https {
            match cli.tls_connect(ip, parsed.port, &parsed.host, false) {
                Ok(s) => s,
                Err(e) => {
                    return fail_outcome(
                        format!("TLS handshake failed ({host_str}:{}): {e}", parsed.port),
                        0,
                        start_ns,
                        trace,
                    );
                }
            }
        } else {
            match cli.tcp_connect(ip, parsed.port) {
                Ok(s) => s,
                Err(e) => {
                    return fail_outcome(
                        format!("TCP connect failed ({host_str}:{}): {e}", parsed.port),
                        0,
                        start_ns,
                        trace,
                    );
                }
            }
        };

        let default_port = if parsed.https { 443 } else { 80 };
        let host_hdr = if parsed.port != default_port {
            format!("{host_str}:{}", parsed.port)
        } else {
            host_str.clone()
        };
        let req_str = format!(
            "GET {path_str} HTTP/1.1\r\nHost: {host_hdr}\r\nUser-Agent: GetFlow/0.1 (FreeModOS)\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
        );
        if let Err(e) = cli.send_all(sock, req_str.as_bytes()) {
            cli.close_sock(sock);
            return fail_outcome(format!("Send failed: {e}"), 0, start_ns, trace);
        }

        // Read HTTP response header
        let mut hdr_buf: Vec<u8> = Vec::new();
        let head = loop {
            match cli.recv_chunk(sock, 65536) {
                Ok(0) => {
                    cli.close_sock(sock);
                    return fail_outcome(
                        String::from("Remote peer closed connection before HTTP headers"),
                        0,
                        start_ns,
                        trace,
                    );
                }
                Ok(n) => {
                    hdr_buf.extend_from_slice(cli.shm_slice(n));
                    if let Some(h) = parse_response_head(&hdr_buf) {
                        break h;
                    }
                    if hdr_buf.len() > MAX_HEADER_BYTES {
                        cli.close_sock(sock);
                        return fail_outcome(
                            String::from("HTTP response headers exceeded 32 KiB"),
                            0,
                            start_ns,
                            trace,
                        );
                    }
                }
                Err(e) => {
                    cli.close_sock(sock);
                    return fail_outcome(format!("Receive error: {e}"), 0, start_ns, trace);
                }
            }
        };

        trace.push(format!(
            "[http] {} {path_str} -> HTTP {}",
            if parsed.https { "HTTPS" } else { "HTTP" },
            head.status
        ));

        // Follow redirects
        if matches!(head.status, 301 | 302 | 303 | 307 | 308) && hop < MAX_REDIRECTS {
            cli.close_sock(sock);
            if let Some(loc) = head.location {
                if let Some(next) = resolve_redirect(&parsed, &loc) {
                    trace.push(format!(
                        "[redir] Hop {} -> {}",
                        hop + 1,
                        String::from_utf8_lossy(&loc)
                    ));
                    parsed = next;
                    continue;
                }
            }
            return fail_outcome(
                format!("HTTP {} redirect missing valid Location", head.status),
                head.status,
                start_ns,
                trace,
            );
        }

        if head.status < 200 || head.status >= 300 {
            cli.close_sock(sock);
            return fail_outcome(
                format!("Server returned HTTP {}", head.status),
                head.status,
                start_ns,
                trace,
            );
        }

        // Open output file under /home/.appdata/getflow/downloads/
        let mut out_fd = if storage::ensure_downloads_dir() {
            syscall::open(save_path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC).ok()
        } else {
            None
        };
        let mut disk_ok = out_fd.is_some();

        let mut sha = Sha256::new();
        let mut chunked_dec = ChunkedDecoder::new();
        let mut total_bytes: u64 = 0;
        let mut capped = false;

        let mut ingest = |slice: &[u8]| -> bool {
            if slice.is_empty() {
                return true;
            }
            if head.chunked {
                let res = chunked_dec.feed(slice, |part| -> Result<(), &'static str> {
                    let room = MAX_DOWNLOAD_BYTES.saturating_sub(total_bytes) as usize;
                    let take = part.len().min(room);
                    if take > 0 {
                        sha.update(&part[..take]);
                        total_bytes += take as u64;
                        if let Some(fd) = out_fd {
                            if io::write_all(fd, &part[..take]).is_err() {
                                disk_ok = false;
                            }
                        }
                    }
                    if take < part.len() {
                        capped = true;
                    }
                    Ok(())
                });
                res.is_ok() && !chunked_dec.is_done() && !capped
            } else {
                let take_cl = if let Some(cl) = head.content_length {
                    let rem = cl.saturating_sub(total_bytes) as usize;
                    slice.len().min(rem)
                } else {
                    slice.len()
                };
                let room = MAX_DOWNLOAD_BYTES.saturating_sub(total_bytes) as usize;
                let take = take_cl.min(room);
                if take > 0 {
                    sha.update(&slice[..take]);
                    total_bytes += take as u64;
                    if let Some(fd) = out_fd {
                        if io::write_all(fd, &slice[..take]).is_err() {
                            disk_ok = false;
                        }
                    }
                }
                if take < take_cl {
                    capped = true;
                    false
                } else if let Some(cl) = head.content_length {
                    total_bytes < cl
                } else {
                    true
                }
            }
        };

        let mut keep_reading = true;
        if head.header_end < hdr_buf.len() {
            keep_reading = ingest(&hdr_buf[head.header_end..]);
        }
        drop(hdr_buf);

        while keep_reading {
            match cli.recv_chunk(sock, 65536) {
                Ok(0) => break,
                Ok(n) => {
                    let chunk = cli.shm_slice(n);
                    keep_reading = ingest(chunk);
                }
                Err(e) => {
                    trace.push(format!("[warn] Stream ended early: {e}"));
                    break;
                }
            }
        }

        if let Some(fd) = out_fd.take() {
            let _ = syscall::close(fd);
        }
        cli.close_sock(sock);

        let digest = sha.finalize_hex();
        let ms = elapsed_ms(start_ns);
        let short_sha = &digest[..16.min(digest.len())];
        let summary = if capped {
            format!(
                "HTTP {} • {} (4 MiB cap) in {}ms • SHA {}...",
                head.status,
                format_bytes(total_bytes),
                ms,
                short_sha
            )
        } else {
            format!(
                "HTTP {} • {} in {}ms • SHA {}...",
                head.status,
                format_bytes(total_bytes),
                ms,
                short_sha
            )
        };
        trace.push(format!(
            "[done] Saved {} ({}) -> SHA-256 {}",
            if disk_ok { save_path.as_str() } else { "(memory)" },
            format_bytes(total_bytes),
            short_sha
        ));

        return HttpFetchOutcome {
            ok: true,
            http_status: head.status,
            bytes_received: total_bytes,
            content_length: head.content_length,
            elapsed_ms: ms,
            sha256_hex: digest,
            saved_path: save_path,
            saved_on_disk: disk_ok,
            summary,
            trace_lines: trace,
        };
    }

    fail_outcome(
        String::from("Exceeded maximum redirect limit (5)"),
        0,
        start_ns,
        trace,
    )
}
