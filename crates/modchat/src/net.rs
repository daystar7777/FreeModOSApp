//! Bounded-timeout bare-metal HTTP/HTTPS REST client using `fetch::net::NetClient`.
//! Never invoked during startup — only on explicit user Send (Live mode) or Test Endpoint clicks.

use alloc::string::String;
use alloc::vec::Vec;
use fetch::http::{parse_response_head, ChunkedDecoder};
use fetch::net::NetClient;
use userlib::syscall;

use crate::engine::{
    build_http_probe_request, build_http_wire_request, parse_ipv4, EndpointProfile,
    ParsedEndpointUrl,
};

const NETWORK_TIMEOUT_NS: u64 = 5_000_000_000; // strict 5-second ceiling
const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_BODY_BYTES: usize = 256 * 1024;

pub struct HttpCallOutcome {
    pub status_code: u16,
    pub rtt_ms: u32,
    pub body: String,
    pub transport_err: Option<&'static str>,
}

fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        unsafe {
            core::ptr::write_volatile(b, 0);
        }
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

fn execute_http(
    parsed: &ParsedEndpointUrl,
    mut wire_req: Vec<u8>,
    insecure_tls: bool,
) -> HttpCallOutcome {
    let start_ns = syscall::clock_ns();
    let deadline_ns = start_ns.saturating_add(NETWORK_TIMEOUT_NS);

    let elapsed_ms = |t0: u64| -> u32 {
        (syscall::clock_ns().saturating_sub(t0) / 1_000_000).min(u32::MAX as u64) as u32
    };

    let mut cli = match NetClient::connect_until(deadline_ns) {
        Ok(c) => c,
        Err(e) => {
            zeroize_bytes(&mut wire_req);
            return HttpCallOutcome {
                status_code: 0,
                rtt_ms: elapsed_ms(start_ns),
                body: String::new(),
                transport_err: Some(e),
            };
        }
    };

    let ip = if let Some(ip) = parse_ipv4(&parsed.host) {
        ip
    } else if parsed.host.eq_ignore_ascii_case("localhost") {
        [127, 0, 0, 1]
    } else {
        match cli.resolve(parsed.host.as_bytes()) {
            Ok(ip) => ip,
            Err(e) => {
                zeroize_bytes(&mut wire_req);
                return HttpCallOutcome {
                    status_code: 0,
                    rtt_ms: elapsed_ms(start_ns),
                    body: String::new(),
                    transport_err: Some(e),
                };
            }
        }
    };

    let sock = if parsed.https {
        match cli.tls_connect(ip, parsed.port, parsed.host.as_bytes(), insecure_tls) {
            Ok(s) => s,
            Err(e) => {
                zeroize_bytes(&mut wire_req);
                return HttpCallOutcome {
                    status_code: 0,
                    rtt_ms: elapsed_ms(start_ns),
                    body: String::new(),
                    transport_err: Some(e),
                };
            }
        }
    } else {
        match cli.tcp_connect(ip, parsed.port) {
            Ok(s) => s,
            Err(e) => {
                zeroize_bytes(&mut wire_req);
                return HttpCallOutcome {
                    status_code: 0,
                    rtt_ms: elapsed_ms(start_ns),
                    body: String::new(),
                    transport_err: Some(e),
                };
            }
        }
    };

    let send_res = cli.send_all(sock, &wire_req);
    zeroize_bytes(&mut wire_req);
    if let Err(e) = send_res {
        cli.close_sock(sock);
        return HttpCallOutcome {
            status_code: 0,
            rtt_ms: elapsed_ms(start_ns),
            body: String::new(),
            transport_err: Some(e),
        };
    }

    // Read response headers
    let mut hdr_buf: Vec<u8> = Vec::new();
    let head = loop {
        if syscall::clock_ns() >= deadline_ns {
            cli.close_sock(sock);
            return HttpCallOutcome {
                status_code: 0,
                rtt_ms: elapsed_ms(start_ns),
                body: String::new(),
                transport_err: Some("network request timed out"),
            };
        }
        match cli.recv_chunk(sock, 65536) {
            Ok(0) => {
                cli.close_sock(sock);
                return HttpCallOutcome {
                    status_code: 0,
                    rtt_ms: elapsed_ms(start_ns),
                    body: String::new(),
                    transport_err: Some("connection closed before HTTP headers"),
                };
            }
            Ok(n) => {
                hdr_buf.extend_from_slice(cli.shm_slice(n));
                if let Some(h) = parse_response_head(&hdr_buf) {
                    break h;
                }
                if hdr_buf.len() > MAX_HEADER_BYTES {
                    cli.close_sock(sock);
                    return HttpCallOutcome {
                        status_code: 0,
                        rtt_ms: elapsed_ms(start_ns),
                        body: String::new(),
                        transport_err: Some("HTTP response headers too large"),
                    };
                }
            }
            Err(e) => {
                cli.close_sock(sock);
                return HttpCallOutcome {
                    status_code: 0,
                    rtt_ms: elapsed_ms(start_ns),
                    body: String::new(),
                    transport_err: Some(e),
                };
            }
        }
    };

    let mut body_bytes: Vec<u8> = Vec::new();
    let mut chunk_dec = ChunkedDecoder::new();
    let initial_body = &hdr_buf[head.header_end..];

    fn append_bounded(dst: &mut Vec<u8>, slice: &[u8]) -> Result<(), &'static str> {
        if slice.is_empty() {
            return Ok(());
        }
        let room = MAX_BODY_BYTES.saturating_sub(dst.len());
        let take = slice.len().min(room);
        dst.extend_from_slice(&slice[..take]);
        Ok(())
    }

    if head.chunked {
        let _ = chunk_dec.feed(initial_body, |c| append_bounded(&mut body_bytes, c));
    } else {
        let _ = append_bounded(&mut body_bytes, initial_body);
    }

    let need_more = |dec: &ChunkedDecoder, collected: usize| -> bool {
        if collected >= MAX_BODY_BYTES {
            return false;
        }
        if head.chunked {
            !dec.is_done()
        } else if let Some(cl) = head.content_length {
            (collected as u64) < cl
        } else {
            true
        }
    };

    while need_more(&chunk_dec, body_bytes.len()) {
        if syscall::clock_ns() >= deadline_ns {
            break;
        }
        match cli.recv_chunk(sock, 65536) {
            Ok(0) => break,
            Ok(n) => {
                let slice = cli.shm_slice(n);
                if head.chunked {
                    if chunk_dec
                        .feed(slice, |c| append_bounded(&mut body_bytes, c))
                        .is_err()
                    {
                        break;
                    }
                } else {
                    let _ = append_bounded(&mut body_bytes, slice);
                }
            }
            Err(_) => break,
        }
    }

    cli.close_sock(sock);
    let body = String::from_utf8_lossy(&body_bytes).into_owned();
    HttpCallOutcome {
        status_code: head.status,
        rtt_ms: elapsed_ms(start_ns),
        body,
        transport_err: None,
    }
}

pub fn send_chat_request(profile: &EndpointProfile, json_body: &str) -> HttpCallOutcome {
    let Some((parsed, wire)) = build_http_wire_request(profile, json_body, false) else {
        return HttpCallOutcome {
            status_code: 0,
            rtt_ms: 0,
            body: String::new(),
            transport_err: Some("invalid endpoint URL (must start with http:// or https://)"),
        };
    };
    execute_http(&parsed, wire.into_bytes(), profile.insecure_tls)
}

pub fn test_endpoint(profile: &EndpointProfile) -> HttpCallOutcome {
    let Some((parsed, wire)) = build_http_probe_request(profile, false) else {
        return HttpCallOutcome {
            status_code: 0,
            rtt_ms: 0,
            body: String::new(),
            transport_err: Some("invalid endpoint URL"),
        };
    };
    execute_http(&parsed, wire.into_bytes(), profile.insecure_tls)
}
