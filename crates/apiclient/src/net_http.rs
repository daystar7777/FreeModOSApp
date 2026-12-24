//! Bounded live HTTP/1.1 & HTTPS transport via `fetch::net::NetClient::connect_until`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use fetch::http::{parse_url, resolve_redirect, ChunkedDecoder};
use fetch::net::NetClient;
use userlib::syscall;

use crate::engine::{
    build_http_request_wire, parse_full_response_head, parse_http_url, parse_ipv4_literal,
    ApiRequest, ApiResponse, Environment, HttpMethod, ParsedHttpUrl, UrlScheme,
};

const REQUEST_TIMEOUT_NS: u64 = 5_000_000_000; // 5 seconds max total budget
const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_BODY_BYTES: usize = 256 * 1024;
const MAX_REDIRECTS: usize = 5;

fn elapsed_ms(start_ns: u64) -> u64 {
    syscall::clock_ns().saturating_sub(start_ns) / 1_000_000
}

fn net_error_response(
    err_title: &str,
    detail: &str,
    url: &str,
    wire_trace: String,
    start_ns: u64,
) -> ApiResponse {
    let ms = elapsed_ms(start_ns);
    let body = format!(
        "{{\n  \"error\": \"{}\",\n  \"detail\": \"{}\",\n  \"url\": \"{}\",\n  \"elapsed_ms\": {},\n  \"tip\": \"If running offline, switch Env to Mock or try a mock:// URL.\"\n}}",
        escape_json(err_title),
        escape_json(detail),
        escape_json(url),
        ms
    );
    ApiResponse {
        status: 0,
        reason: err_title.to_string(),
        elapsed_ms: ms,
        byte_len: body.len(),
        source_tag: String::from("Error"),
        headers: Vec::new(),
        raw_body: body.clone(),
        pretty_body: body,
        wire_trace,
        is_json: true,
    }
}

fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

pub fn execute_http_request(
    req: &ApiRequest,
    resolved_url: &str,
    env: Environment,
) -> ApiResponse {
    let start_ns = syscall::clock_ns();
    let deadline_ns = start_ns.saturating_add(REQUEST_TIMEOUT_NS);

    let Some(mut parsed) = parse_http_url(resolved_url) else {
        return net_error_response(
            "Invalid URL",
            "URL must start with http://, https://, or mock://",
            resolved_url,
            String::from("# Invalid URL syntax — request not transmitted."),
            start_ns,
        );
    };

    let (first_wire, first_trace) = build_http_request_wire(req, &parsed, env);
    let mut current_url_str = resolved_url.to_string();

    let mut cli = match NetClient::connect_until(deadline_ns) {
        Ok(c) => c,
        Err(e) => {
            return net_error_response("Net Unavailable", e, &current_url_str, first_trace, start_ns);
        }
    };

    let mut wire_bytes = first_wire;
    let mut wire_trace = first_trace;

    for hop in 0..=MAX_REDIRECTS {
        if hop > 0 {
            let (wb, wt) = build_http_request_wire(req, &parsed, env);
            wire_bytes = wb;
            wire_trace.push_str(&format!("\n# Redirect hop {hop} -> {current_url_str}\n"));
            wire_trace.push_str(&wt);
        }

        let ip = if let Some(ip4) = parse_ipv4_literal(&parsed.host) {
            ip4
        } else {
            match cli.resolve(parsed.host.as_bytes()) {
                Ok(ip) => ip,
                Err(e) => {
                    return net_error_response("DNS Error", e, &current_url_str, wire_trace, start_ns);
                }
            }
        };

        let sock = match parsed.scheme {
            UrlScheme::Https => match cli.tls_connect(ip, parsed.port, parsed.host.as_bytes(), false) {
                Ok(s) => s,
                Err(e) => {
                    return net_error_response("TLS Error", e, &current_url_str, wire_trace, start_ns);
                }
            },
            UrlScheme::Http | UrlScheme::Mock => match cli.tcp_connect(ip, parsed.port) {
                Ok(s) => s,
                Err(e) => {
                    return net_error_response("Connect Error", e, &current_url_str, wire_trace, start_ns);
                }
            },
        };

        if let Err(e) = cli.send_all(sock, &wire_bytes) {
            cli.close_sock(sock);
            return net_error_response("Send Error", e, &current_url_str, wire_trace, start_ns);
        }

        // Read response headers up to MAX_HEADER_BYTES
        let mut hdr_buf: Vec<u8> = Vec::new();
        let head = loop {
            match cli.recv_chunk(sock, 65536) {
                Ok(0) => {
                    cli.close_sock(sock);
                    return net_error_response(
                        "Empty Reply",
                        "Remote peer closed connection before sending HTTP headers",
                        &current_url_str,
                        wire_trace,
                        start_ns,
                    );
                }
                Ok(n) => {
                    hdr_buf.extend_from_slice(cli.shm_slice(n));
                    if let Some(h) = parse_full_response_head(&hdr_buf) {
                        break h;
                    }
                    if hdr_buf.len() > MAX_HEADER_BYTES {
                        cli.close_sock(sock);
                        return net_error_response(
                            "Header Limit",
                            "Response headers exceeded 32 KiB limit",
                            &current_url_str,
                            wire_trace,
                            start_ns,
                        );
                    }
                }
                Err(e) => {
                    cli.close_sock(sock);
                    return net_error_response("Recv Error", e, &current_url_str, wire_trace, start_ns);
                }
            }
        };

        wire_trace.push_str("\n<<< RESPONSE\n");
        for line in head.raw_head_text.lines() {
            wire_trace.push_str("< ");
            wire_trace.push_str(line.trim_end_matches('\r'));
            wire_trace.push('\n');
        }

        // Handle 3xx redirects for GET/HEAD automatically
        if matches!(head.status, 301 | 302 | 303 | 307 | 308)
            && matches!(req.method, HttpMethod::Get | HttpMethod::Head)
            && hop < MAX_REDIRECTS
        {
            if let Some(loc) = head.location.as_ref() {
                if let Some(base_u) = parse_url(current_url_str.as_bytes()) {
                    if let Some(next_u) = resolve_redirect(&base_u, loc.as_bytes()) {
                        cli.close_sock(sock);
                        let scheme_str = if next_u.https { "https" } else { "http" };
                        let host_str = String::from_utf8_lossy(&next_u.host).into_owned();
                        let path_str = String::from_utf8_lossy(&next_u.path).into_owned();
                        let next_scheme = if next_u.https {
                            UrlScheme::Https
                        } else {
                            UrlScheme::Http
                        };
                        current_url_str = if next_u.port != next_scheme.default_port() {
                            format!("{scheme_str}://{host_str}:{}{path_str}", next_u.port)
                        } else {
                            format!("{scheme_str}://{host_str}{path_str}")
                        };
                        parsed = ParsedHttpUrl {
                            scheme: next_scheme,
                            host: host_str,
                            port: next_u.port,
                            path_and_query: path_str,
                        };
                        continue;
                    }
                }
            }
        }

        // Read response body (skip for HEAD or 204/304)
        let mut body_bytes: Vec<u8> = Vec::new();
        let no_body = req.method == HttpMethod::Head || head.status == 204 || head.status == 304;
        let mut truncated = false;

        if !no_body {
            let mut dec = ChunkedDecoder::new();
            let mut total_rx: u64 = 0;

            let mut ingest = |slice: &[u8]| -> bool {
                if slice.is_empty() {
                    return true;
                }
                if head.chunked {
                    let res = dec.feed(slice, |part| -> Result<(), &'static str> {
                        total_rx += part.len() as u64;
                        let room = MAX_BODY_BYTES.saturating_sub(body_bytes.len());
                        if room > 0 {
                            let take = part.len().min(room);
                            body_bytes.extend_from_slice(&part[..take]);
                            if take < part.len() {
                                truncated = true;
                            }
                        } else {
                            truncated = true;
                        }
                        Ok(())
                    });
                    res.is_ok() && !dec.is_done() && !truncated
                } else {
                    let take_cl = if let Some(cl) = head.content_length {
                        let rem = cl.saturating_sub(total_rx) as usize;
                        slice.len().min(rem)
                    } else {
                        slice.len()
                    };
                    total_rx += take_cl as u64;
                    let room = MAX_BODY_BYTES.saturating_sub(body_bytes.len());
                    if room > 0 {
                        let take = take_cl.min(room);
                        body_bytes.extend_from_slice(&slice[..take]);
                        if take < take_cl {
                            truncated = true;
                        }
                    } else if take_cl > 0 {
                        truncated = true;
                    }
                    if truncated {
                        false
                    } else if let Some(cl) = head.content_length {
                        total_rx < cl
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
                        let slice = cli.shm_slice(n);
                        keep_reading = ingest(slice);
                    }
                    Err(_) => break,
                }
            }
        }

        cli.close_sock(sock);
        let mut raw_body = String::from_utf8_lossy(&body_bytes).into_owned();
        if truncated {
            raw_body.push_str("\n\n[... response truncated at 256 KiB ...]");
        }
        return ApiResponse::from_parts(
            head.status,
            head.reason,
            elapsed_ms(start_ns),
            parsed.scheme.as_tag(),
            head.headers,
            raw_body,
            wire_trace,
        );
    }

    net_error_response(
        "Redirect Loop",
        "Exceeded maximum redirect limit (5)",
        &current_url_str,
        wire_trace,
        start_ns,
    )
}
