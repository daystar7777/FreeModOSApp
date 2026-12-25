//! On-demand, strictly bounded FreeModOS network diagnostics via `fetch::net::NetClient`.
//! Never called at startup — only invoked when the user clicks Probe Live, Scan Live, or NIC Info.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use fetch::http::{parse_response_head, parse_url};
use fetch::net::NetClient;
use userlib::syscall;

use crate::engine::{
    extract_host_from_input, format_ipv4, parse_ipv4, service_name, NicSnapshot, PortScanRow,
    PortState, ProbeProto, ProbeSample,
};

const PROBE_TIMEOUT_NS: u64 = 5_000_000_000;
const NIC_TIMEOUT_NS: u64 = 3_000_000_000;
const PER_PORT_TIMEOUT_NS: u64 = 900_000_000;
const MAX_LIVE_SCAN_PORTS: usize = 16;

fn elapsed_ms(start_ns: u64) -> u32 {
    let dt = syscall::clock_ns().saturating_sub(start_ns);
    (dt / 1_000_000).min(u32::MAX as u64) as u32
}

fn http_status_label(code: u16) -> String {
    let reason = match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved",
        302 => "Found",
        304 => "Not Mod",
        307 | 308 => "Redirect",
        400 => "Bad Req",
        401 => "Unauth",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "No Method",
        500 => "Srv Err",
        502 => "Bad GW",
        503 => "Unavail",
        _ => "HTTP",
    };
    format!("{code} {reason}")
}

pub fn probe_nic_status() -> Result<NicSnapshot, &'static str> {
    let deadline = syscall::clock_ns().saturating_add(NIC_TIMEOUT_NS);
    let cli = NetClient::connect_until(deadline)?;
    let st = cli.wait_dhcp()?;
    Ok(NicSnapshot {
        ip: st.ip,
        mask: st.mask,
        gw: st.gw,
        dns: st.dns,
        mac: st.mac,
    })
}

fn parse_tcp_host_port(raw: &str, default_port: u16) -> Option<(String, u16)> {
    let s = raw
        .trim()
        .strip_prefix("https://")
        .or_else(|| raw.trim().strip_prefix("http://"))
        .unwrap_or(raw.trim());
    let auth = s.split(['/', '?', '#']).next().unwrap_or("").trim();
    if auth.is_empty() {
        return None;
    }
    if let Some((h, p_str)) = auth.rsplit_once(':') {
        let port = p_str.trim().parse::<u16>().ok().filter(|&p| p > 0)?;
        let host = h.trim();
        if host.is_empty() {
            return None;
        }
        Some((host.to_string(), port))
    } else {
        Some((auth.to_string(), default_port))
    }
}

fn err_sample(target: &str, proto: ProbeProto, ip: String, dns_ms: u32, conn_ms: u32, start_ns: u64, msg: &str) -> ProbeSample {
    ProbeSample {
        seq: 0,
        target: target.to_string(),
        proto,
        resolved_ip: ip,
        status_label: msg.to_string(),
        status_code: None,
        dns_ms,
        connect_ms: conn_ms,
        total_ms: elapsed_ms(start_ns),
        ok: false,
        live: true,
    }
}

pub fn run_live_probe(raw_target: &str, proto: ProbeProto) -> ProbeSample {
    let t0 = syscall::clock_ns();
    let deadline = t0.saturating_add(PROBE_TIMEOUT_NS);
    let trimmed = raw_target.trim();
    if trimmed.is_empty() {
        return err_sample(raw_target, proto, "-".to_string(), 0, 0, t0, "Empty target");
    }

    let (https, host, port, path) = match proto {
        ProbeProto::Tcp => match parse_tcp_host_port(trimmed, 80) {
            Some((h, p)) => (false, h, p, String::from("/")),
            None => return err_sample(trimmed, proto, "-".to_string(), 0, 0, t0, "Bad host:port"),
        },
        ProbeProto::Http | ProbeProto::Https => {
            let full_url = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                trimmed.to_string()
            } else if proto == ProbeProto::Https {
                format!("https://{trimmed}")
            } else {
                format!("http://{trimmed}")
            };
            match parse_url(full_url.as_bytes()) {
                Some(u) => (
                    u.https,
                    String::from_utf8_lossy(&u.host).into_owned(),
                    u.port,
                    String::from_utf8_lossy(&u.path).into_owned(),
                ),
                None => return err_sample(trimmed, proto, "-".to_string(), 0, 0, t0, "Invalid URL"),
            }
        }
    };

    let mut cli = match NetClient::connect_until(deadline) {
        Ok(c) => c,
        Err(e) => return err_sample(trimmed, proto, "-".to_string(), 0, 0, t0, e),
    };

    let t_dns = syscall::clock_ns();
    let (ip, dns_ms) = if let Some(literal) = parse_ipv4(&host) {
        (literal, 0)
    } else {
        match cli.resolve(host.as_bytes()) {
            Ok(resolved) => (resolved, elapsed_ms(t_dns)),
            Err(e) => return err_sample(trimmed, proto, "-".to_string(), elapsed_ms(t_dns), 0, t0, e),
        }
    };
    let ip_str = format_ipv4(ip);

    let t_conn = syscall::clock_ns();
    let sock_id = if proto == ProbeProto::Https || https {
        match cli.tls_connect(ip, port, host.as_bytes(), false) {
            Ok(s) => s,
            Err(e) => return err_sample(trimmed, proto, ip_str, dns_ms, elapsed_ms(t_conn), t0, e),
        }
    } else {
        match cli.tcp_connect(ip, port) {
            Ok(s) => s,
            Err(e) => return err_sample(trimmed, proto, ip_str, dns_ms, elapsed_ms(t_conn), t0, e),
        }
    };
    let connect_ms = elapsed_ms(t_conn).max(1);

    if proto == ProbeProto::Tcp {
        cli.close_sock(sock_id);
        let total_ms = elapsed_ms(t0).max(1);
        return ProbeSample {
            seq: 0,
            target: trimmed.to_string(),
            proto,
            resolved_ip: ip_str,
            status_label: format!("TCP OPEN :{port}"),
            status_code: None,
            dns_ms,
            connect_ms,
            total_ms,
            ok: true,
            live: true,
        };
    }

    let default_port = if https { 443 } else { 80 };
    let host_hdr = if port == default_port {
        host.clone()
    } else {
        format!("{host}:{port}")
    };
    let req = format!(
        "HEAD {path} HTTP/1.1\r\nHost: {host_hdr}\r\nUser-Agent: NetProbe/0.2\r\nAccept: */*\r\nConnection: close\r\n\r\n"
    );

    if let Err(e) = cli.send_all(sock_id, req.as_bytes()) {
        cli.close_sock(sock_id);
        return err_sample(trimmed, proto, ip_str, dns_ms, connect_ms, t0, e);
    }

    let mut head_buf: Vec<u8> = Vec::with_capacity(2048);
    let mut parsed_status: Option<u16> = None;
    for _ in 0..8 {
        match cli.recv_chunk(sock_id, 2048) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(4096usize.saturating_sub(head_buf.len()));
                head_buf.extend_from_slice(&cli.shm_slice(n)[..take]);
                if let Some(h) = parse_response_head(&head_buf) {
                    parsed_status = Some(h.status);
                    break;
                }
                if head_buf.len() >= 4096 {
                    break;
                }
            }
            Err(e) => {
                cli.close_sock(sock_id);
                return err_sample(trimmed, proto, ip_str, dns_ms, connect_ms, t0, e);
            }
        }
    }

    cli.close_sock(sock_id);
    let total_ms = elapsed_ms(t0).max(1);
    match parsed_status {
        Some(code) => ProbeSample {
            seq: 0,
            target: trimmed.to_string(),
            proto,
            resolved_ip: ip_str,
            status_label: http_status_label(code),
            status_code: Some(code),
            dns_ms,
            connect_ms,
            total_ms,
            ok: true,
            live: true,
        },
        None => err_sample(trimmed, proto, ip_str, dns_ms, connect_ms, t0, "No HTTP head"),
    }
}

pub fn run_live_port_scan(raw_host: &str, ports: &[u16]) -> (Option<[u8; 4]>, Vec<PortScanRow>, &'static str) {
    let t0 = syscall::clock_ns();
    let overall_deadline = t0.saturating_add(PROBE_TIMEOUT_NS);
    let host = extract_host_from_input(raw_host);
    if host.is_empty() {
        return (None, Vec::new(), "Empty scan host");
    }

    let ip = if let Some(lit) = parse_ipv4(&host) {
        lit
    } else {
        let dns_deadline = overall_deadline.min(t0.saturating_add(2_000_000_000));
        let Ok(cli) = NetClient::connect_until(dns_deadline) else {
            return (None, Vec::new(), "Network service unavailable");
        };
        match cli.resolve(host.as_bytes()) {
            Ok(resolved) => resolved,
            Err(e) => return (None, Vec::new(), e),
        }
    };

    let mut rows = Vec::with_capacity(ports.len().min(MAX_LIVE_SCAN_PORTS));
    let mut budget_hit = false;

    for &port in ports.iter().take(MAX_LIVE_SCAN_PORTS) {
        let now = syscall::clock_ns();
        if now >= overall_deadline {
            budget_hit = true;
            rows.push(PortScanRow {
                port,
                state: PortState::Timeout,
                rtt_ms: 0,
                service: service_name(port),
                note: "5s scan budget reached".to_string(),
                live: true,
            });
            continue;
        }
        let p_deadline = overall_deadline.min(now.saturating_add(PER_PORT_TIMEOUT_NS));
        match NetClient::connect_until(p_deadline) {
            Ok(cli) => match cli.tcp_connect(ip, port) {
                Ok(sock) => {
                    let rtt = elapsed_ms(now).max(1);
                    cli.close_sock(sock);
                    rows.push(PortScanRow {
                        port,
                        state: PortState::Open,
                        rtt_ms: rtt,
                        service: service_name(port),
                        note: "Live TCP handshake OK".to_string(),
                        live: true,
                    });
                }
                Err(e) => {
                    let rtt = elapsed_ms(now);
                    let is_timeout = e.contains("timed out");
                    rows.push(PortScanRow {
                        port,
                        state: if is_timeout {
                            PortState::Timeout
                        } else {
                            PortState::Closed
                        },
                        rtt_ms: if is_timeout { 0 } else { rtt },
                        service: service_name(port),
                        note: format!("Live: {e}"),
                        live: true,
                    });
                }
            },
            Err(e) => {
                rows.push(PortScanRow {
                    port,
                    state: PortState::Closed,
                    rtt_ms: 0,
                    service: service_name(port),
                    note: format!("Net err: {e}"),
                    live: true,
                });
            }
        }
    }

    let summary = if budget_hit {
        "bounded 5s scan"
    } else if ports.len() > MAX_LIVE_SCAN_PORTS {
        "live (first 16 ports)"
    } else {
        "live TCP scan"
    };
    (Some(ip), rows, summary)
}
