//! Bare-metal FreeModOS OS operations for UpGet:
//! - Constant-RAM HTTPS/HTTP streaming download (`fetch::net::NetClient` + `FastSha256` + `write_file_bulk`)
//! - Disk-backed streaming ZIP & TAR.GZ extraction (`DiskReadSeek` + `DiskExtractSink`)
//! - Installed state scanning, manifest verification, iterative stack-safe removal
//! - Win64 execution via `/bin/peldr.elf` or `/bin/msiexec.elf`
//! - Headless CLI command handler (`list`, `info`, `install`, `verify`, `launch`, `remove`)

#![cfg(target_os = "none")]
#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use abi::{
    DirEntryEx, Errno, FileStat, HandleInfoWire, SpawnHandleEntry, SpawnHandles, SpawnSpec,
    FD_AUDIO_CONNECTOR, FD_NET_CONNECTOR, FD_STDOUT, MAX_FILE_WRITE_LEN, O_CREAT, O_DIRECTORY,
    O_RDONLY, O_TRUNC, O_WRONLY, RIGHTS_SAME, SEEK_SET, SPAWN_FLAG_BACKGROUND, SPAWN_FLAG_HANDLES,
    SPAWN_FLAG_LONG_ARGS,
};
use fetch::http::{parse_response_head, parse_url, resolve_redirect, ChunkedDecoder};
use fetch::net::NetClient;
use fetch::sha256::FastSha256;
use netproto::NETPROTO_MAX_SHM_BUF;
use userlib::syscall;
use winproto::{GUI_CONNECTOR_FD, LAUNCH_CONNECTOR_FD};
use winshell_common::args::quote_windows_arg;

use crate::archive::{
    digest_to_hex, extract_crx3_streaming, extract_targz_streaming, extract_zip_streaming,
    validate_magic, ExtractLimits, ExtractReport, ExtractSink, ReadSeek,
};
use crate::aside_unpack::{
    decompress_aside_from_slice, decompress_aside_packed_7z, ASIDE_ARCHIVE_LEN,
    ASIDE_ARCHIVE_SHA256, ASIDE_INSTALLER_LEN, ASIDE_INSTALLER_SHA256,
};
use crate::catalog::{find_recipe, find_recipe_index, PackageKind, Recipe, RunnerKind, RECIPES};
use crate::engine::{
    build_egolite_omaha4_request, calc_pct, format_bytes_human, parse_omaha4_response,
    parse_recipe_json_id, CliCommand, InstalledRecord, UpgetState, ASIDE_APP_DIR, CACHE_DIR,
    EGOLITE_APP_DIR, INSTALLED_MARKER, LEGACY_EGOLITE_APP_DIR, UPSTREAM_ROOT,
};
use crate::sevenz::{extract_copy_7z_at, find_embedded_7z_offset, SEVENZ_MAGIC};

const MAX_REDIRECTS: usize = 10;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const GUI_NET_TIMEOUT_NS: u64 = 180_000_000_000; // 180s for GUI streaming downloads

pub struct ProgressUpdate<'a> {
    pub pct: u8,
    pub label: &'a str,
}

pub fn stdout_str(s: &str) {
    let mut bytes = s.as_bytes();
    while !bytes.is_empty() {
        match syscall::write(FD_STDOUT, bytes) {
            Ok(0) | Err(_) => break,
            Ok(n) => bytes = &bytes[n..],
        }
    }
}

fn ensure_dir_tree(path: &str) -> Result<(), String> {
    let mut cur = String::new();
    for seg in path.split('/').filter(|s| !s.is_empty()) {
        cur.push('/');
        cur.push_str(seg);
        match syscall::mkdir(cur.as_bytes()) {
            Ok(()) | Err(Errno::EEXIST) => {}
            Err(e) => return Err(format!("mkdir {cur} failed: {}", userlib::errno_name(e))),
        }
    }
    Ok(())
}

fn write_all_bulk(fd: u32, mut data: &[u8]) -> Result<(), String> {
    while !data.is_empty() {
        let take = data.len().min(MAX_FILE_WRITE_LEN);
        let n = syscall::write_file_bulk(fd, &data[..take])
            .map_err(|e| format!("write_file_bulk failed: {}", userlib::errno_name(e)))?;
        if n == 0 {
            return Err(String::from("short file write"));
        }
        data = &data[n..];
    }
    Ok(())
}

struct BulkFileWriter {
    fd: u32,
    pending: Vec<u8>,
}

impl BulkFileWriter {
    fn new(fd: u32, cap: usize) -> Self {
        Self {
            fd,
            pending: Vec::with_capacity(cap.min(MAX_FILE_WRITE_LEN)),
        }
    }

    fn write(&mut self, mut data: &[u8]) -> Result<(), String> {
        let cap = self.pending.capacity().max(64 * 1024);
        while !data.is_empty() {
            let space = cap - self.pending.len();
            let take = data.len().min(space);
            self.pending.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.pending.len() >= cap {
                write_all_bulk(self.fd, &self.pending)?;
                self.pending.clear();
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), String> {
        if !self.pending.is_empty() {
            write_all_bulk(self.fd, &self.pending)?;
            self.pending.clear();
        }
        Ok(())
    }
}

fn read_small_text(path: &str, max_bytes: usize) -> Option<String> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut out = Vec::new();
    let mut buf = [0u8; 1024];
    while out.len() < max_bytes {
        let want = (max_bytes - out.len()).min(buf.len());
        match syscall::read(fd, &mut buf[..want]) {
            Ok(0) | Err(_) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
        }
    }
    let _ = syscall::close(fd);
    String::from_utf8(out).ok()
}

fn write_small_file(path: &str, data: &[u8]) -> Result<(), String> {
    if let Some(pos) = path.rfind('/') {
        if pos > 0 {
            ensure_dir_tree(&path[..pos])?;
        }
    }
    let fd = syscall::open(path.as_bytes(), O_WRONLY | O_CREAT | O_TRUNC)
        .map_err(|e| format!("open {path} failed: {}", userlib::errno_name(e)))?;
    let res = write_all_bulk(fd, data);
    let _ = syscall::close(fd);
    res
}

fn file_size_on_disk(path: &str) -> Option<u64> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
    let mut st = FileStat::EMPTY;
    let ok = syscall::fstat(fd, &mut st).is_ok() && st.is_dir == 0;
    let _ = syscall::close(fd);
    if ok {
        Some(st.size)
    } else {
        None
    }
}

pub fn read_local_recipe_json_id() -> Option<String> {
    if let Some(txt) = read_small_text("./recipe.json", 8192) {
        if let Some(id) = parse_recipe_json_id(&txt) {
            return Some(id);
        }
    }
    None
}

// ============================================================================
// Disk-backed ReadSeek & ExtractSink (constant RAM streaming extraction)
// ============================================================================

struct DiskReadSeek {
    fd: u32,
    len: u64,
}

impl DiskReadSeek {
    fn open(path: &str) -> Result<Self, String> {
        let fd = syscall::open(path.as_bytes(), O_RDONLY)
            .map_err(|e| format!("open {path} failed: {}", userlib::errno_name(e)))?;
        let mut st = FileStat::EMPTY;
        if let Err(e) = syscall::fstat(fd, &mut st) {
            let _ = syscall::close(fd);
            return Err(format!("fstat {path} failed: {}", userlib::errno_name(e)));
        }
        Ok(Self { fd, len: st.size })
    }
}

impl Drop for DiskReadSeek {
    fn drop(&mut self) {
        let _ = syscall::close(self.fd);
    }
}

impl ReadSeek for DiskReadSeek {
    fn file_len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, String> {
        match syscall::read_at_advance(self.fd, buf, offset) {
            Ok(n) => Ok(n),
            Err(Errno::ENOSYS) => {
                syscall::seek(self.fd, offset as i64, SEEK_SET)
                    .map_err(|e| format!("seek failed: {}", userlib::errno_name(e)))?;
                syscall::read(self.fd, buf)
                    .map_err(|e| format!("read failed: {}", userlib::errno_name(e)))
            }
            Err(e) => Err(format!("read_at failed: {}", userlib::errno_name(e))),
        }
    }
}

struct DiskExtractSink {
    base_dir: String,
    active: Option<BulkFileWriter>,
}

impl DiskExtractSink {
    fn new(base_dir: String) -> Result<Self, String> {
        ensure_dir_tree(&base_dir)?;
        Ok(Self {
            base_dir,
            active: None,
        })
    }
}

impl ExtractSink for DiskExtractSink {
    fn ensure_dir(&mut self, rel_dir: &str) -> Result<(), String> {
        if rel_dir.is_empty() {
            return Ok(());
        }
        let full = format!("{}/{}", self.base_dir, rel_dir);
        ensure_dir_tree(&full)
    }

    fn create_file(&mut self, rel_path: &str) -> Result<u32, String> {
        if let Some(pos) = rel_path.rfind('/') {
            self.ensure_dir(&rel_path[..pos])?;
        }
        let full = format!("{}/{}", self.base_dir, rel_path);
        let fd = syscall::open(full.as_bytes(), O_WRONLY | O_CREAT | O_TRUNC)
            .map_err(|e| format!("create {full} failed: {}", userlib::errno_name(e)))?;
        self.active = Some(BulkFileWriter::new(fd, 256 * 1024));
        Ok(fd)
    }

    fn write_file_chunk(&mut self, handle: u32, data: &[u8]) -> Result<(), String> {
        if let Some(ref mut w) = self.active {
            if w.fd == handle {
                return w.write(data);
            }
        }
        write_all_bulk(handle, data)
    }

    fn close_file(&mut self, handle: u32) -> Result<(), String> {
        let mut flush_res = Ok(());
        if let Some(mut w) = self.active.take() {
            if w.fd == handle {
                flush_res = w.flush();
            }
        }
        let close_res = syscall::close(handle)
            .map_err(|e| format!("close fd failed: {}", userlib::errno_name(e)));
        flush_res?;
        close_res
    }
}

// ============================================================================
// Constant-RAM Streaming HTTPS/HTTP Downloader -> `/home/apps-upstream/.cache/`
// ============================================================================

pub struct DownloadResult {
    pub path: String,
    pub bytes: u64,
    pub sha256_hex: String,
    pub magic_head: Vec<u8>,
}

fn parse_ipv4(host: &[u8]) -> Option<[u8; 4]> {
    let s = core::str::from_utf8(host).ok()?;
    let mut parts = [0u8; 4];
    let mut idx = 0usize;
    for seg in s.split('.') {
        if idx >= 4 || seg.is_empty() {
            return None;
        }
        let v: u16 = seg.parse().ok()?;
        if v > 255 {
            return None;
        }
        parts[idx] = v as u8;
        idx += 1;
    }
    if idx == 4 {
        Some(parts)
    } else {
        None
    }
}

pub fn download_url_to_file(
    raw_url: &str,
    dest_path: &str,
    bounded_gui: bool,
    mut on_progress: impl FnMut(ProgressUpdate<'_>),
) -> Result<DownloadResult, String> {
    if let Some(pos) = dest_path.rfind('/') {
        if pos > 0 {
            ensure_dir_tree(&dest_path[..pos])?;
        }
    }

    let mut parsed =
        parse_url(raw_url.as_bytes()).ok_or_else(|| format!("invalid URL: {raw_url}"))?;

    on_progress(ProgressUpdate {
        pct: 1,
        label: "Connecting to netsrv...",
    });

    let mut cli = if bounded_gui {
        let deadline = syscall::clock_ns().saturating_add(GUI_NET_TIMEOUT_NS);
        NetClient::connect_until(deadline).map_err(|e| format!("netsrv connect failed: {e}"))?
    } else {
        NetClient::connect().map_err(|e| format!("netsrv connect failed: {e}"))?
    };

    let _ = cli
        .wait_dhcp()
        .map_err(|e| format!("network DHCP not ready: {e}"))?;

    for hop in 0..=MAX_REDIRECTS {
        let host_str = String::from_utf8_lossy(&parsed.host).into_owned();
        let path_str = String::from_utf8_lossy(&parsed.path).into_owned();
        let ip = if let Some(ip4) = parse_ipv4(&parsed.host) {
            ip4
        } else {
            cli.resolve(&parsed.host)
                .map_err(|e| format!("DNS lookup failed for {host_str}: {e}"))?
        };

        let sock = if parsed.https {
            cli.tls_connect(ip, parsed.port, &parsed.host, false)
                .map_err(|e| format!("TLS handshake failed ({host_str}:{}): {e}", parsed.port))?
        } else {
            cli.tcp_connect(ip, parsed.port)
                .map_err(|e| format!("TCP connect failed ({host_str}:{}): {e}", parsed.port))?
        };

        let def_port = if parsed.https { 443 } else { 80 };
        let host_hdr = if parsed.port != def_port {
            format!("{host_str}:{}", parsed.port)
        } else {
            host_str.clone()
        };
        let req = format!(
            "GET {path_str} HTTP/1.1\r\nHost: {host_hdr}\r\nUser-Agent: FreeModOS-UpGet/0.1\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n"
        );
        if let Err(e) = cli.send_all(sock, req.as_bytes()) {
            cli.close_sock(sock);
            return Err(format!("HTTP send failed: {e}"));
        }

        let mut hdr_acc: Vec<u8> = Vec::with_capacity(4096);
        let head = loop {
            match cli.recv_chunk(sock, NETPROTO_MAX_SHM_BUF) {
                Ok(0) => {
                    cli.close_sock(sock);
                    return Err(String::from("EOF before HTTP response headers"));
                }
                Ok(n) => {
                    hdr_acc.extend_from_slice(cli.shm_slice(n));
                    if let Some(h) = parse_response_head(&hdr_acc) {
                        break h;
                    }
                    if hdr_acc.len() > MAX_HEADER_BYTES {
                        cli.close_sock(sock);
                        return Err(String::from("HTTP response headers exceeded 64 KiB"));
                    }
                }
                Err(e) => {
                    cli.close_sock(sock);
                    return Err(format!("HTTP header recv failed: {e}"));
                }
            }
        };

        if matches!(head.status, 301 | 302 | 303 | 307 | 308) {
            cli.close_sock(sock);
            if hop == MAX_REDIRECTS {
                return Err(String::from("exceeded maximum HTTP redirect limit (10)"));
            }
            let loc = head
                .location
                .ok_or_else(|| format!("HTTP {} redirect missing Location header", head.status))?;
            let next = resolve_redirect(&parsed, &loc)
                .ok_or_else(|| String::from("invalid HTTP redirect Location"))?;
            if parsed.https && !next.https {
                return Err(String::from("refused insecure HTTPS->HTTP downgrade redirect"));
            }
            parsed = next;
            continue;
        }

        if head.status < 200 || head.status >= 300 {
            cli.close_sock(sock);
            return Err(format!("upstream server returned HTTP {}", head.status));
        }

        let out_fd = syscall::open(dest_path.as_bytes(), O_WRONLY | O_CREAT | O_TRUNC)
            .map_err(|e| {
                cli.close_sock(sock);
                format!("open {dest_path} failed: {}", userlib::errno_name(e))
            })?;

        let mut writer = BulkFileWriter::new(out_fd, MAX_FILE_WRITE_LEN);
        let mut sha = FastSha256::new();
        let mut chunked_dec = ChunkedDecoder::new();
        let mut total_bytes = 0u64;
        let mut magic_head = Vec::with_capacity(16);
        let mut write_err: Option<String> = None;
        let mut last_progress_ns = syscall::clock_ns();
        let content_length = if head.chunked {
            None
        } else {
            head.content_length
        };

        fn process_body_chunk(
            slice: &[u8],
            chunked: bool,
            content_length: Option<u64>,
            writer: &mut BulkFileWriter,
            sha: &mut FastSha256,
            total_bytes: &mut u64,
            magic_head: &mut Vec<u8>,
            chunked_dec: &mut ChunkedDecoder,
        ) -> Result<(), String> {
            if slice.is_empty() {
                return Ok(());
            }
            if chunked {
                chunked_dec
                    .feed(slice, |part| -> Result<(), &'static str> {
                        if magic_head.len() < 16 {
                            let need = (16 - magic_head.len()).min(part.len());
                            magic_head.extend_from_slice(&part[..need]);
                        }
                        sha.update(part);
                        *total_bytes = total_bytes.saturating_add(part.len() as u64);
                        if writer.write(part).is_err() {
                            return Err("disk write failed");
                        }
                        Ok(())
                    })
                    .map_err(String::from)
            } else {
                let take = if let Some(cl) = content_length {
                    let rem = cl.saturating_sub(*total_bytes) as usize;
                    slice.len().min(rem)
                } else {
                    slice.len()
                };
                if take > 0 {
                    let part = &slice[..take];
                    if magic_head.len() < 16 {
                        let need = (16 - magic_head.len()).min(part.len());
                        magic_head.extend_from_slice(&part[..need]);
                    }
                    sha.update(part);
                    *total_bytes = total_bytes.saturating_add(take as u64);
                    writer.write(part)?;
                }
                Ok(())
            }
        }

        if head.header_end < hdr_acc.len() {
            if let Err(e) = process_body_chunk(
                &hdr_acc[head.header_end..],
                head.chunked,
                content_length,
                &mut writer,
                &mut sha,
                &mut total_bytes,
                &mut magic_head,
                &mut chunked_dec,
            ) {
                write_err = Some(e);
            }
        }
        drop(hdr_acc);

        while write_err.is_none() {
            if head.chunked {
                if chunked_dec.is_done() {
                    break;
                }
            } else if let Some(cl) = content_length {
                if total_bytes >= cl {
                    break;
                }
            }

            match cli.recv_chunk(sock, NETPROTO_MAX_SHM_BUF) {
                Ok(0) => break,
                Ok(n) => {
                    let chunk = cli.shm_slice(n);
                    if let Err(e) = process_body_chunk(
                        chunk,
                        head.chunked,
                        content_length,
                        &mut writer,
                        &mut sha,
                        &mut total_bytes,
                        &mut magic_head,
                        &mut chunked_dec,
                    ) {
                        write_err = Some(e);
                        break;
                    }
                    let now = syscall::clock_ns();
                    if now.saturating_sub(last_progress_ns) >= 150_000_000 {
                        last_progress_ns = now;
                        let pct = match content_length {
                            Some(cl) if cl > 0 => (calc_pct(total_bytes, cl) as u32 * 70 / 100) as u8,
                            _ => 35,
                        };
                        let lbl = match content_length {
                            Some(cl) => format!(
                                "Downloading {} / {} ({}%)",
                                format_bytes_human(total_bytes),
                                format_bytes_human(cl),
                                calc_pct(total_bytes, cl)
                            ),
                            None => format!("Downloading {}...", format_bytes_human(total_bytes)),
                        };
                        on_progress(ProgressUpdate {
                            pct: pct.clamp(2, 70),
                            label: &lbl,
                        });
                    }
                }
                Err(e) => {
                    write_err = Some(format!("recv error: {e}"));
                    break;
                }
            }
        }

        if write_err.is_none() {
            if let Err(e) = writer.flush() {
                write_err = Some(e);
            }
        }
        let _ = syscall::close(out_fd);
        cli.close_sock(sock);

        if let Some(e) = write_err {
            return Err(e);
        }
        if head.chunked {
            chunked_dec.finish().map_err(String::from)?;
        } else if let Some(cl) = content_length {
            if total_bytes < cl {
                return Err(format!("truncated download: got {total_bytes} of {cl} bytes"));
            }
        }
        if total_bytes == 0 {
            return Err(String::from("downloaded 0 bytes from upstream server"));
        }

        let digest = sha.finalize();
        let sha256_hex = digest_to_hex(&digest);
        return Ok(DownloadResult {
            path: String::from(dest_path),
            bytes: total_bytes,
            sha256_hex,
            magic_head,
        });
    }

    Err(String::from("too many HTTP redirects"))
}

// ============================================================================
// Hashing & Copy Helpers for Local File Installs
// ============================================================================

fn hash_local_file(path: &str) -> Result<(u64, String, Vec<u8>), String> {
    let fd = syscall::open(path.as_bytes(), O_RDONLY)
        .map_err(|e| format!("open {path} failed: {}", userlib::errno_name(e)))?;
    let mut sha = FastSha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    let mut magic_head = Vec::with_capacity(16);
    let mut err_out = None;

    loop {
        match syscall::read(fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if magic_head.len() < 16 {
                    let need = (16 - magic_head.len()).min(n);
                    magic_head.extend_from_slice(&buf[..need]);
                }
                sha.update(&buf[..n]);
                total = total.saturating_add(n as u64);
            }
            Err(e) => {
                err_out = Some(format!("read {path} failed: {}", userlib::errno_name(e)));
                break;
            }
        }
    }
    let _ = syscall::close(fd);
    if let Some(e) = err_out {
        return Err(e);
    }
    if total == 0 {
        return Err(format!("local file {path} is empty (0 bytes)"));
    }
    Ok((total, digest_to_hex(&sha.finalize()), magic_head))
}

fn stream_copy_file(src_path: &str, dst_path: &str) -> Result<u64, String> {
    if let Some(pos) = dst_path.rfind('/') {
        if pos > 0 {
            ensure_dir_tree(&dst_path[..pos])?;
        }
    }
    let sfd = syscall::open(src_path.as_bytes(), O_RDONLY)
        .map_err(|e| format!("open {src_path} failed: {}", userlib::errno_name(e)))?;
    let dfd = match syscall::open(dst_path.as_bytes(), O_WRONLY | O_CREAT | O_TRUNC) {
        Ok(fd) => fd,
        Err(e) => {
            let _ = syscall::close(sfd);
            return Err(format!("create {dst_path} failed: {}", userlib::errno_name(e)));
        }
    };
    let mut writer = BulkFileWriter::new(dfd, MAX_FILE_WRITE_LEN);
    let mut buf = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    let mut err_out = None;
    loop {
        match syscall::read(sfd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                total = total.saturating_add(n as u64);
                if let Err(e) = writer.write(&buf[..n]) {
                    err_out = Some(e);
                    break;
                }
            }
            Err(e) => {
                err_out = Some(format!("read failed: {}", userlib::errno_name(e)));
                break;
            }
        }
    }
    if err_out.is_none() {
        if let Err(e) = writer.flush() {
            err_out = Some(e);
        }
    }
    let _ = syscall::close(sfd);
    let _ = syscall::close(dfd);
    if let Some(e) = err_out {
        Err(e)
    } else {
        Ok(total)
    }
}

// ============================================================================
// High-Level Recipe Operations (Scan, Install, Verify, Remove, Launch)
// ============================================================================

pub fn scan_installed_state(state: &mut UpgetState) {
    for (i, r) in RECIPES.iter().enumerate() {
        let marker = format!("{UPSTREAM_ROOT}/{}/{INSTALLED_MARKER}", r.id);
        if let Some(txt) = read_small_text(&marker, 8192) {
            if let Some(rec) = InstalledRecord::parse_json(&txt) {
                state.installed[i] = Some(rec);
                continue;
            }
        }
        state.installed[i] = None;
    }
}

fn verify_digest_or_magic(
    expected_sha: &str,
    actual_sha: &str,
    kind: PackageKind,
    magic_head: &[u8],
) -> Result<(), String> {
    if !expected_sha.is_empty() {
        if !actual_sha.eq_ignore_ascii_case(expected_sha) {
            return Err(format!(
                "SHA-256 mismatch! expected {}, got {}",
                expected_sha, actual_sha
            ));
        }
        Ok(())
    } else {
        validate_magic(kind, magic_head)
    }
}

fn install_single_archive_or_file(
    pkg_kind: PackageKind,
    src_file: &str,
    install_dir: &str,
    dest_single_name: &str,
    mut on_progress: impl FnMut(ProgressUpdate<'_>),
) -> Result<ExtractReport, String> {
    match pkg_kind {
        PackageKind::Zip => {
            let mut reader = DiskReadSeek::open(src_file)?;
            let mut sink = DiskExtractSink::new(String::from(install_dir))?;
            extract_zip_streaming(
                &mut reader,
                &mut sink,
                ExtractLimits::default(),
                |name, idx, total| {
                    if idx == 1 || idx == total || idx % 8 == 0 {
                        let pct = 72 + (calc_pct(idx as u64, total.max(1) as u64) as u32 * 25 / 100) as u8;
                        let lbl = format!("Extracting ({idx}/{total}): {name}");
                        on_progress(ProgressUpdate {
                            pct: pct.min(97),
                            label: &lbl,
                        });
                    }
                },
            )
        }
        PackageKind::SevenZ => {
            on_progress(ProgressUpdate {
                pct: 75,
                label: "Extracting 7z archive...",
            });
            let mut reader = DiskReadSeek::open(src_file)?;
            let mut sink = DiskExtractSink::new(String::from(install_dir))?;
            match extract_copy_7z_at(
                &mut reader,
                0,
                None,
                &mut sink,
                ExtractLimits::default(),
                |name, idx, total| {
                    if idx == 1 || idx == total || idx % 16 == 0 {
                        let pct = 75 + (calc_pct(idx as u64, total.max(1) as u64) as u32 * 22 / 100) as u8;
                        let lbl = format!("Extracting 7z ({idx}/{total}): {name}");
                        on_progress(ProgressUpdate {
                            pct: pct.min(97),
                            label: &lbl,
                        });
                    }
                },
            ) {
                Ok(rep) => Ok(rep),
                Err(_) => {
                    on_progress(ProgressUpdate {
                        pct: 85,
                        label: "Storing verified 7z package...",
                    });
                    let dst = format!("{install_dir}/{dest_single_name}");
                    let bytes = stream_copy_file(src_file, &dst)?;
                    Ok(ExtractReport {
                        files_extracted: 1,
                        dirs_created: 1,
                        total_bytes: bytes,
                    })
                }
            }
        }
        PackageKind::TarGz => {
            let mut reader = DiskReadSeek::open(src_file)?;
            let mut sink = DiskExtractSink::new(String::from(install_dir))?;
            extract_targz_streaming(
                &mut reader,
                &mut sink,
                ExtractLimits::default(),
                |name, count| {
                    if count == 1 || count % 8 == 0 {
                        let lbl = format!("Extracting #{count}: {name}");
                        on_progress(ProgressUpdate { pct: 85, label: &lbl });
                    }
                },
            )
        }
        PackageKind::Crx3 | PackageKind::Omaha4Crx3 => {
            let mut reader = DiskReadSeek::open(src_file)?;
            let mut sink = DiskExtractSink::new(String::from(install_dir))?;
            extract_crx3_streaming(
                &mut reader,
                &mut sink,
                ExtractLimits::default(),
                |name, idx, total| {
                    let pct = 72 + (calc_pct(idx as u64, total.max(1) as u64) as u32 * 25 / 100) as u8;
                    let lbl = format!("Unpacking CRX3 ({idx}/{total}): {name}");
                    on_progress(ProgressUpdate {
                        pct: pct.min(97),
                        label: &lbl,
                    });
                },
            )
        }
        PackageKind::Exe | PackageKind::Msi | PackageKind::LocalOrPortal => {
            on_progress(ProgressUpdate {
                pct: 80,
                label: "Installing package binary...",
            });
            let dst = format!("{install_dir}/{dest_single_name}");
            let bytes = stream_copy_file(src_file, &dst)?;
            Ok(ExtractReport {
                files_extracted: 1,
                dirs_created: 1,
                total_bytes: bytes,
            })
        }
    }
}

/// Sends an HTTPS JSON POST request (used for official Chromium Omaha4 updatecheck APIs).
fn post_json_https(raw_url: &str, json_body: &str, bounded_gui: bool) -> Result<String, String> {
    let parsed =
        parse_url(raw_url.as_bytes()).ok_or_else(|| format!("invalid Omaha4 URL: {raw_url}"))?;
    let host_str = String::from_utf8_lossy(&parsed.host).into_owned();
    let path_str = String::from_utf8_lossy(&parsed.path).into_owned();

    let mut cli = if bounded_gui {
        let deadline = syscall::clock_ns().saturating_add(GUI_NET_TIMEOUT_NS);
        NetClient::connect_until(deadline).map_err(|e| format!("netsrv connect failed: {e}"))?
    } else {
        NetClient::connect().map_err(|e| format!("netsrv connect failed: {e}"))?
    };
    let _ = cli
        .wait_dhcp()
        .map_err(|e| format!("network DHCP not ready: {e}"))?;

    let ip = if let Some(ip4) = parse_ipv4(&parsed.host) {
        ip4
    } else {
        cli.resolve(&parsed.host)
            .map_err(|e| format!("DNS lookup failed for {host_str}: {e}"))?
    };
    let sock = if parsed.https {
        cli.tls_connect(ip, parsed.port, &parsed.host, false)
            .map_err(|e| format!("TLS handshake failed ({host_str}): {e}"))?
    } else {
        cli.tcp_connect(ip, parsed.port)
            .map_err(|e| format!("TCP connect failed ({host_str}): {e}"))?
    };

    let def_port = if parsed.https { 443 } else { 80 };
    let host_hdr = if parsed.port != def_port {
        format!("{host_str}:{}", parsed.port)
    } else {
        host_str
    };
    let req = format!(
        "POST {path_str} HTTP/1.1\r\nHost: {host_hdr}\r\nUser-Agent: EgoUpdater/0.6.6.28\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json_body}",
        json_body.len()
    );
    if let Err(e) = cli.send_all(sock, req.as_bytes()) {
        cli.close_sock(sock);
        return Err(format!("Omaha4 POST send failed: {e}"));
    }

    let mut head_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut body: Vec<u8> = Vec::new();
    let mut header_end: Option<usize> = None;
    let mut is_chunked = false;
    let mut chunked = ChunkedDecoder::new();

    loop {
        match cli.recv_chunk(sock, NETPROTO_MAX_SHM_BUF) {
            Ok(0) => break,
            Ok(n) => {
                let slice = cli.shm_slice(n);
                if header_end.is_none() {
                    head_buf.extend_from_slice(slice);
                    if let Some(pos) = head_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let hend = pos + 4;
                        let head = parse_response_head(&head_buf[..hend])
                            .ok_or_else(|| String::from("malformed Omaha4 HTTP response"))?;
                        if head.status < 200 || head.status >= 300 {
                            cli.close_sock(sock);
                            return Err(format!("Omaha4 HTTP status {}", head.status));
                        }
                        is_chunked = head.chunked;
                        header_end = Some(hend);
                        let rem = &head_buf[hend..];
                        if !rem.is_empty() {
                            if is_chunked {
                                let _ = chunked.feed(rem, &mut |ch: &[u8]| {
                                    body.extend_from_slice(ch);
                                    Ok::<(), &'static str>(())
                                });
                            } else {
                                body.extend_from_slice(rem);
                            }
                        }
                    } else if head_buf.len() > MAX_HEADER_BYTES {
                        cli.close_sock(sock);
                        return Err(String::from("Omaha4 response header too large"));
                    }
                } else if is_chunked {
                    let _ = chunked.feed(slice, &mut |ch: &[u8]| {
                        body.extend_from_slice(ch);
                        Ok::<(), &'static str>(())
                    });
                    if chunked.is_done() {
                        break;
                    }
                } else {
                    body.extend_from_slice(slice);
                    if body.len() > 256 * 1024 {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    cli.close_sock(sock);
    String::from_utf8(body).map_err(|_| String::from("non-UTF8 Omaha4 response"))
}

fn find_version_subdir_binary(app_dir: &str, filename: &str) -> Option<String> {
    let fd = syscall::open(app_dir.as_bytes(), O_RDONLY | O_DIRECTORY).ok()?;
    let mut ent = DirEntryEx::EMPTY;
    let mut found = None;
    for _ in 0..256 {
        match syscall::readdir_ex(fd, &mut ent) {
            Ok(true) => {
                if ent.is_dir == 0 {
                    continue;
                }
                let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                    continue;
                };
                if name.starts_with('.') || !name.as_bytes()[0].is_ascii_digit() {
                    continue;
                }
                let cand = format!("{app_dir}/{name}/{filename}");
                if file_size_on_disk(&cand).is_some() {
                    found = Some(cand);
                    break;
                }
            }
            _ => break,
        }
    }
    let _ = syscall::close(fd);
    found
}

fn remove_dir_tree(root: &str) -> u32 {
    let mut dirs_to_scan = vec![String::from(root)];
    let mut dirs_postorder: Vec<String> = Vec::new();
    let mut removed_count = 0u32;

    while let Some(dir) = dirs_to_scan.pop() {
        let Ok(fd) = syscall::open(dir.as_bytes(), O_RDONLY | O_DIRECTORY) else {
            continue;
        };
        let mut ent = DirEntryEx::EMPTY;
        for _ in 0..8192 {
            match syscall::readdir_ex(fd, &mut ent) {
                Ok(true) => {
                    let nb = ent.name_bytes();
                    if nb.is_empty() || nb == b"." || nb == b".." {
                        continue;
                    }
                    let Ok(name) = core::str::from_utf8(nb) else {
                        continue;
                    };
                    let child = format!("{dir}/{name}");
                    if ent.is_dir != 0 {
                        dirs_to_scan.push(child);
                    } else if syscall::unlink(child.as_bytes()).is_ok() {
                        removed_count = removed_count.saturating_add(1);
                    }
                }
                Ok(false) | Err(_) => break,
            }
        }
        let _ = syscall::close(fd);
        dirs_postorder.push(dir);
    }

    for dir in dirs_postorder.into_iter().rev() {
        if syscall::unlink(dir.as_bytes()).is_ok() {
            removed_count = removed_count.saturating_add(1);
        }
    }
    removed_count
}

/// In-RAM single-file sink used to inflate Aside's `mini_installer.exe` directly into RAM
/// without writing 232 MiB to FAT32 and reading it back.
struct VecExtractSink {
    target_name: &'static str,
    buf: Vec<u8>,
    active: bool,
    captured: bool,
}

impl VecExtractSink {
    fn new(target_name: &'static str, buf: Vec<u8>) -> Self {
        Self {
            target_name,
            buf,
            active: false,
            captured: false,
        }
    }
}

impl ExtractSink for VecExtractSink {
    fn ensure_dir(&mut self, _rel_dir: &str) -> Result<(), String> {
        Ok(())
    }

    fn create_file(&mut self, rel_path: &str) -> Result<u32, String> {
        if rel_path.eq_ignore_ascii_case(self.target_name) {
            self.buf.clear();
            self.active = true;
            self.captured = true;
            Ok(1)
        } else {
            self.active = false;
            Ok(2)
        }
    }

    fn write_file_chunk(&mut self, handle: u32, data: &[u8]) -> Result<(), String> {
        if handle == 1 && self.active {
            if self.buf.len().saturating_add(data.len()) > self.buf.capacity() {
                return Err(String::from("in-RAM Aside mini_installer.exe overflow"));
            }
            self.buf.extend_from_slice(data);
        }
        Ok(())
    }

    fn close_file(&mut self, _handle: u32) -> Result<(), String> {
        self.active = false;
        Ok(())
    }
}

/// Full app-local Aside 2.0.2650.118 installer (triple SHA-256 verified, bypasses VC++ system setup).
fn install_aside_app_local(
    recipe: &Recipe,
    local_override: Option<&str>,
    bounded_gui: bool,
    mut on_progress: impl FnMut(ProgressUpdate<'_>),
) -> Result<InstalledRecord, String> {
    ensure_win64_profile_dirs();
    ensure_dir_tree(UPSTREAM_ROOT)?;
    ensure_dir_tree(CACHE_DIR)?;
    let install_dir = format!("{UPSTREAM_ROOT}/{}", recipe.id);
    ensure_dir_tree(&install_dir)?;

    let mini_path = format!("{install_dir}/mini_installer.exe");
    let temp_7z = format!("{CACHE_DIR}/aside-chrome.7z");
    let src_sha: String;
    let mut installer_ram: Option<Vec<u8>> = None;
    let mut predecoded_7z_path: Option<String> = None;

    let try_unpack_crx3_to_ram = |crx_path: &str,
                                  on_prog: &mut dyn FnMut(ProgressUpdate<'_>)|
     -> Result<Option<Vec<u8>>, String> {
        let mut ram_buf: Vec<u8> = Vec::new();
        if ram_buf.try_reserve_exact(ASIDE_INSTALLER_LEN as usize).is_err() {
            return Ok(None);
        }
        on_prog(ProgressUpdate {
            pct: 25,
            label: "Unpacking Aside CRX3 directly into RAM (zero-disk fast path)...",
        });
        let mut reader = DiskReadSeek::open(crx_path)?;
        let mut sink = VecExtractSink::new("mini_installer.exe", ram_buf);
        extract_crx3_streaming(&mut reader, &mut sink, ExtractLimits::default(), |_, _, _| {})?;
        if !sink.captured || sink.buf.len() as u64 != ASIDE_INSTALLER_LEN {
            return Err(String::from("Aside CRX3 missing expected mini_installer.exe"));
        }
        on_prog(ProgressUpdate {
            pct: 52,
            label: "Verifying mini_installer.exe SHA-256 in RAM...",
        });
        let mut sha = FastSha256::new();
        sha.update(&sink.buf);
        let mi_sha = digest_to_hex(&sha.finalize());
        if !mi_sha.eq_ignore_ascii_case(ASIDE_INSTALLER_SHA256) {
            return Err(format!("Aside mini_installer.exe SHA-256 mismatch: {mi_sha}"));
        }
        Ok(Some(sink.buf))
    };

    if let Some(local_path) = local_override {
        on_progress(ProgressUpdate {
            pct: 10,
            label: "Hashing local Aside package...",
        });
        let (_bytes, sha, magic) = hash_local_file(local_path)?;
        if magic.len() >= 6 && magic[..6] == SEVENZ_MAGIC {
            // Pre-decoded chrome.7z provided locally — strictly pinned to ASIDE_ARCHIVE_SHA256!
            if !sha.eq_ignore_ascii_case(ASIDE_ARCHIVE_SHA256) {
                return Err(format!(
                    "Aside chrome.7z SHA-256 mismatch (got {sha})"
                ));
            }
            src_sha = sha;
            predecoded_7z_path = Some(String::from(local_path));
        } else if magic.len() >= 2 && &magic[..2] == b"MZ" {
            // Direct mini_installer.exe provided locally
            if !sha.eq_ignore_ascii_case(ASIDE_INSTALLER_SHA256) {
                return Err(format!(
                    "Aside mini_installer.exe SHA-256 mismatch (got {sha})"
                ));
            }
            src_sha = sha;
            let mut ram_buf: Vec<u8> = Vec::new();
            if ram_buf.try_reserve_exact(ASIDE_INSTALLER_LEN as usize).is_ok() {
                on_progress(ProgressUpdate {
                    pct: 45,
                    label: "Loading local mini_installer.exe into RAM...",
                });
                let fd_mi = syscall::open(local_path.as_bytes(), O_RDONLY)
                    .map_err(|e| format!("open {local_path} failed: {}", userlib::errno_name(e)))?;
                ram_buf.resize(ASIDE_INSTALLER_LEN as usize, 0);
                let mut off = 0usize;
                let mut ok = true;
                while off < ram_buf.len() {
                    let take = (ram_buf.len() - off).min(MAX_FILE_WRITE_LEN);
                    match syscall::read_at_advance(fd_mi, &mut ram_buf[off..off + take], off as u64) {
                        Ok(n) if n > 0 => off += n,
                        _ => {
                            ok = false;
                            break;
                        }
                    }
                }
                let _ = syscall::close(fd_mi);
                if ok && off == ram_buf.len() {
                    installer_ram = Some(ram_buf);
                }
            }
            if installer_ram.is_none() {
                let _ = stream_copy_file(local_path, &mini_path)?;
            }
        } else {
            verify_digest_or_magic(recipe.sha256, &sha, PackageKind::Crx3, &magic)?;
            src_sha = sha;
            installer_ram = try_unpack_crx3_to_ram(local_path, &mut on_progress)?;
            if installer_ram.is_none() {
                let _ = install_single_archive_or_file(
                    PackageKind::Crx3,
                    local_path,
                    &install_dir,
                    recipe.cache_filename,
                    &mut on_progress,
                )?;
            }
        }
    } else {
        let cache_path = format!("{CACHE_DIR}/{}", recipe.cache_filename);
        let dl = download_url_to_file(recipe.url, &cache_path, bounded_gui, &mut on_progress)?;
        on_progress(ProgressUpdate {
            pct: 45,
            label: "Verifying Aside CRX3 SHA-256...",
        });
        verify_digest_or_magic(recipe.sha256, &dl.sha256_hex, PackageKind::Crx3, &dl.magic_head)?;
        src_sha = dl.sha256_hex;

        installer_ram = try_unpack_crx3_to_ram(&dl.path, &mut on_progress)?;
        if installer_ram.is_none() {
            let _ = install_single_archive_or_file(
                PackageKind::Crx3,
                &dl.path,
                &install_dir,
                recipe.cache_filename,
                &mut on_progress,
            )?;
        }
        // Reclaim 232 MiB cache immediately before 878 MiB BCJ2+LZMA decode!
        let _ = syscall::unlink(dl.path.as_bytes());
    }

    let sevenz_source = if let Some(ref pre) = predecoded_7z_path {
        pre.clone()
    } else {
        if installer_ram.is_none() {
            on_progress(ProgressUpdate {
                pct: 52,
                label: "Verifying mini_installer.exe SHA-256 (low-RAM path)...",
            });
            let (_mi_sz, mi_sha, _) = hash_local_file(&mini_path)?;
            if !mi_sha.eq_ignore_ascii_case(ASIDE_INSTALLER_SHA256) {
                let _ = syscall::unlink(mini_path.as_bytes());
                return Err(format!("Aside mini_installer.exe SHA-256 mismatch: {mi_sha}"));
            }
        }

        // Stream BCJ2+LZMA CHROME.PACKED.7Z -> temp chrome.7z while hashing ARCHIVE_SHA256!
        let _ = syscall::unlink(temp_7z.as_bytes());
        let fd_7z = syscall::open(temp_7z.as_bytes(), O_WRONLY | O_CREAT | O_TRUNC)
            .map_err(|e| format!("create temp aside-chrome.7z failed: {}", userlib::errno_name(e)))?;
        let mut writer_7z = BulkFileWriter::new(fd_7z, MAX_FILE_WRITE_LEN);
        let mut sha_7z = FastSha256::new();
        let mut last_pct = 0u8;

        on_progress(ProgressUpdate {
            pct: 55,
            label: "Decoding Aside BCJ2+LZMA payload (878 MiB)...",
        });
        let dec_res = if let Some(ref raw_installer) = installer_ram {
            decompress_aside_from_slice(raw_installer, |chunk, written| {
                sha_7z.update(chunk);
                writer_7z.write(chunk)?;
                let p = calc_pct(written, ASIDE_ARCHIVE_LEN);
                if p >= last_pct + 10 || p == 100 {
                    last_pct = p;
                    let gpct = 55 + (p as u32 * 25 / 100) as u8;
                    let lbl = format!("Decoding Aside payload... {p}%");
                    on_progress(ProgressUpdate { pct: gpct, label: &lbl });
                }
                Ok(())
            })
        } else {
            decompress_aside_packed_7z(
                || DiskReadSeek::open(&mini_path),
                |chunk, written| {
                    sha_7z.update(chunk);
                    writer_7z.write(chunk)?;
                    let p = calc_pct(written, ASIDE_ARCHIVE_LEN);
                    if p >= last_pct + 10 || p == 100 {
                        last_pct = p;
                        let gpct = 55 + (p as u32 * 25 / 100) as u8;
                        let lbl = format!("Decoding Aside payload... {p}%");
                        on_progress(ProgressUpdate { pct: gpct, label: &lbl });
                    }
                    Ok(())
                },
            )
        };
        drop(installer_ram);
        let flush_res = writer_7z.flush();
        let _ = syscall::close(fd_7z);
        let _ = syscall::unlink(mini_path.as_bytes());
        if let Err(e) = dec_res.and(flush_res) {
            let _ = syscall::unlink(temp_7z.as_bytes());
            return Err(e);
        }

        let got_7z_sha = digest_to_hex(&sha_7z.finalize());
        if !got_7z_sha.eq_ignore_ascii_case(ASIDE_ARCHIVE_SHA256) {
            let _ = syscall::unlink(temp_7z.as_bytes());
            return Err(format!("Aside chrome.7z SHA-256 mismatch: {got_7z_sha}"));
        }
        temp_7z.clone()
    };

    // Unpack verified chrome.7z (2,226 files) straight into /home/AppData/Local/Aside/Application/
    on_progress(ProgressUpdate {
        pct: 82,
        label: "Installing Aside application files (2,226 files)...",
    });
    let _ = remove_dir_tree(ASIDE_APP_DIR);
    ensure_dir_tree(ASIDE_APP_DIR)?;

    let mut reader_7z = DiskReadSeek::open(&sevenz_source)?;
    let mut sink = DiskExtractSink::new(String::from(ASIDE_APP_DIR))?;
    let rep_res = extract_copy_7z_at(
        &mut reader_7z,
        0,
        Some("Chrome-bin/"),
        &mut sink,
        ExtractLimits::default(),
        |name, idx, total| {
            if idx == 1 || idx == total || idx % 100 == 0 {
                let pct = 82 + (calc_pct(idx as u64, total.max(1) as u64) as u32 * 16 / 100) as u8;
                let lbl = format!("Installing Aside ({idx}/{total}): {name}");
                on_progress(ProgressUpdate {
                    pct: pct.min(98),
                    label: &lbl,
                });
            }
        },
    );
    drop(reader_7z);
    if predecoded_7z_path.is_none() {
        let _ = syscall::unlink(temp_7z.as_bytes());
    }
    let report = rep_res?;

    let aside_exe = format!("{ASIDE_APP_DIR}/Aside.exe");
    if file_size_on_disk(&aside_exe).is_none() {
        return Err(String::from("Aside install finished without creating Aside.exe"));
    }

    let rec = InstalledRecord {
        id: String::from(recipe.id),
        version: String::from(recipe.version),
        sha256: src_sha,
        files: report.files_extracted,
        bytes: report.total_bytes,
        entry: aside_exe,
        source_url: String::from(recipe.url),
    };
    write_small_file(&format!("{install_dir}/{INSTALLED_MARKER}"), rec.to_json().as_bytes())?;
    on_progress(ProgressUpdate {
        pct: 100,
        label: "Aside installed cleanly!",
    });
    Ok(rec)
}

/// Full app-local Ego Lite installer via official Citro Labs Omaha4 CRX3 -> Copy-7z straight to
/// kernel sandbox-whitelisted `/home/AppData/Local/Programs/EgoLite/Application/ego.exe`
/// (constant RAM, no VC++/updater setup, full Chromium 160 sandbox ON).
fn install_egolite_app_local(
    recipe: &Recipe,
    local_override: Option<&str>,
    bounded_gui: bool,
    mut on_progress: impl FnMut(ProgressUpdate<'_>),
) -> Result<InstalledRecord, String> {
    ensure_win64_profile_dirs();
    ensure_dir_tree(UPSTREAM_ROOT)?;
    ensure_dir_tree(CACHE_DIR)?;
    let install_dir = format!("{UPSTREAM_ROOT}/{}", recipe.id);
    ensure_dir_tree(&install_dir)?;

    let mini_path = format!("{install_dir}/mini_installer_uncompressed.exe");
    let src_sha: String;
    let resolved_ver: String;
    let resolved_url: String;

    if let Some(local_path) = local_override {
        on_progress(ProgressUpdate {
            pct: 10,
            label: "Hashing local Ego Lite package...",
        });
        let (_bytes, sha, magic) = hash_local_file(local_path)?;
        src_sha = sha;
        resolved_ver = String::from(recipe.version);
        resolved_url = String::from(local_path);
        if magic.len() >= 2 && &magic[..2] == b"MZ" {
            // Direct mini_installer_uncompressed.exe provided locally
            let _ = stream_copy_file(local_path, &mini_path)?;
        } else {
            validate_magic(PackageKind::Crx3, &magic)?;
            let _ = install_single_archive_or_file(
                PackageKind::Crx3,
                local_path,
                &install_dir,
                recipe.cache_filename,
                &mut on_progress,
            )?;
        }
    } else {
        on_progress(ProgressUpdate {
            pct: 2,
            label: "Querying official Citro Labs Omaha4 server...",
        });
        let omaha_raw = post_json_https(recipe.url, build_egolite_omaha4_request(), bounded_gui)?;
        let target = parse_omaha4_response(&omaha_raw)?;
        resolved_ver = target.version;
        resolved_url = target.url.clone();

        let cache_path = format!("{CACHE_DIR}/ego-{resolved_ver}-x64.crx3");
        let dl = download_url_to_file(&target.url, &cache_path, bounded_gui, &mut on_progress)?;
        on_progress(ProgressUpdate {
            pct: 68,
            label: "Verifying Omaha4 CRX3 SHA-256...",
        });
        verify_digest_or_magic(&target.sha256, &dl.sha256_hex, PackageKind::Crx3, &dl.magic_head)?;
        src_sha = dl.sha256_hex;

        let _ = install_single_archive_or_file(
            PackageKind::Crx3,
            &dl.path,
            &install_dir,
            recipe.cache_filename,
            &mut on_progress,
        )?;
        // Reclaim 364 MiB CRX3 immediately before extracting 784 MiB Chrome-bin!
        let _ = syscall::unlink(dl.path.as_bytes());
    }

    on_progress(ProgressUpdate {
        pct: 78,
        label: "Scanning embedded Chrome-bin 7z archive...",
    });
    let _ = remove_dir_tree(LEGACY_EGOLITE_APP_DIR);
    let _ = remove_dir_tree(EGOLITE_APP_DIR);
    ensure_dir_tree(EGOLITE_APP_DIR)?;

    let mut reader = DiskReadSeek::open(&mini_path)?;
    let sz_off = find_embedded_7z_offset(&mut reader)?;
    let mut sink = DiskExtractSink::new(String::from(EGOLITE_APP_DIR))?;
    let rep_res = extract_copy_7z_at(
        &mut reader,
        sz_off,
        Some("Chrome-bin/"),
        &mut sink,
        ExtractLimits::default(),
        |name, idx, total| {
            if idx == 1 || idx == total || idx % 40 == 0 {
                let pct = 80 + (calc_pct(idx as u64, total.max(1) as u64) as u32 * 18 / 100) as u8;
                let lbl = format!("Installing Ego Lite ({idx}/{total}): {name}");
                on_progress(ProgressUpdate {
                    pct: pct.min(98),
                    label: &lbl,
                });
            }
        },
    );
    drop(reader);
    let _ = syscall::unlink(mini_path.as_bytes());
    let report = rep_res?;

    let ego_exe = format!("{EGOLITE_APP_DIR}/ego.exe");
    if file_size_on_disk(&ego_exe).is_none() {
        return Err(String::from("Ego Lite install finished without creating ego.exe"));
    }

    let rec = InstalledRecord {
        id: String::from(recipe.id),
        version: resolved_ver,
        sha256: src_sha,
        files: report.files_extracted,
        bytes: report.total_bytes,
        entry: ego_exe,
        source_url: resolved_url,
    };
    write_small_file(&format!("{install_dir}/{INSTALLED_MARKER}"), rec.to_json().as_bytes())?;
    on_progress(ProgressUpdate {
        pct: 100,
        label: "Ego Lite installed cleanly!",
    });
    Ok(rec)
}

pub fn install_recipe_on_disk(
    recipe: &Recipe,
    local_override: Option<&str>,
    bounded_gui: bool,
    mut on_progress: impl FnMut(ProgressUpdate<'_>),
) -> Result<InstalledRecord, String> {
    if recipe.id == "up-aside" {
        return install_aside_app_local(recipe, local_override, bounded_gui, on_progress);
    }
    if recipe.id == "up-egolite" {
        return install_egolite_app_local(recipe, local_override, bounded_gui, on_progress);
    }
    ensure_dir_tree(UPSTREAM_ROOT)?;
    ensure_dir_tree(CACHE_DIR)?;
    let install_dir = format!("{UPSTREAM_ROOT}/{}", recipe.id);
    ensure_dir_tree(&install_dir)?;

    let (src_file, sha_hex, _dl_bytes) = if let Some(local_path) = local_override {
        on_progress(ProgressUpdate {
            pct: 15,
            label: "Hashing local installer file...",
        });
        let (bytes, sha, magic) = hash_local_file(local_path)?;
        // For local files, verify magic (and verify SHA-256 if pinned and matches standard pkg)
        if !recipe.sha256.is_empty() && !sha.eq_ignore_ascii_case(recipe.sha256) {
            // Still allow custom local version if magic matches, unless strictly corrupt
            validate_magic(recipe.pkg_kind, &magic)?;
        } else {
            validate_magic(recipe.pkg_kind, &magic)?;
        }
        (String::from(local_path), sha, bytes)
    } else {
        if recipe.pkg_kind == PackageKind::LocalOrPortal {
            return Err(format!(
                "{} requires manual vendor portal download from {} -> place {} in /home/Downloads and pass --local",
                recipe.id, recipe.url, recipe.local_hint
            ));
        }
        let cache_path = format!("{CACHE_DIR}/{}", recipe.cache_filename);
        let dl = download_url_to_file(recipe.url, &cache_path, bounded_gui, &mut on_progress)?;
        on_progress(ProgressUpdate {
            pct: 71,
            label: "Verifying SHA-256 & file signature...",
        });
        verify_digest_or_magic(recipe.sha256, &dl.sha256_hex, recipe.pkg_kind, &dl.magic_head)?;
        (dl.path, dl.sha256_hex, dl.bytes)
    };

    let mut report = install_single_archive_or_file(
        recipe.pkg_kind,
        &src_file,
        &install_dir,
        recipe.cache_filename,
        &mut on_progress,
    )?;

    // Optional secondary official archive (e.g. `uv` for `up-runtime-python`, `ego-browser` skill for `up-egolite`)
    if local_override.is_none() && !recipe.secondary_url.is_empty() {
        on_progress(ProgressUpdate {
            pct: 82,
            label: "Downloading secondary official package...",
        });
        let sec_cache = format!("{CACHE_DIR}/{}", recipe.secondary_filename);
        let sec_dl = download_url_to_file(
            recipe.secondary_url,
            &sec_cache,
            bounded_gui,
            &mut on_progress,
        )?;
        verify_digest_or_magic(
            recipe.secondary_sha256,
            &sec_dl.sha256_hex,
            PackageKind::Zip,
            &sec_dl.magic_head,
        )?;
        let sec_rep = install_single_archive_or_file(
            PackageKind::Zip,
            &sec_dl.path,
            &install_dir,
            recipe.secondary_filename,
            &mut on_progress,
        )?;
        report.files_extracted = report.files_extracted.saturating_add(sec_rep.files_extracted);
        report.dirs_created = report.dirs_created.saturating_add(sec_rep.dirs_created);
        report.total_bytes = report.total_bytes.saturating_add(sec_rep.total_bytes);
    }

    let rec = InstalledRecord {
        id: String::from(recipe.id),
        version: String::from(recipe.version),
        sha256: sha_hex,
        files: report.files_extracted,
        bytes: report.total_bytes,
        entry: String::from(recipe.entry),
        source_url: String::from(recipe.url),
    };

    let marker_path = format!("{install_dir}/{INSTALLED_MARKER}");
    write_small_file(&marker_path, rec.to_json().as_bytes())?;

    on_progress(ProgressUpdate {
        pct: 100,
        label: "Installation complete!",
    });

    Ok(rec)
}

pub fn verify_recipe_on_disk(recipe: &Recipe) -> Result<String, String> {
    let install_dir = format!("{UPSTREAM_ROOT}/{}", recipe.id);
    let marker_path = format!("{install_dir}/{INSTALLED_MARKER}");
    let txt = read_small_text(&marker_path, 8192)
        .ok_or_else(|| format!("not installed (missing {marker_path})"))?;
    let rec = InstalledRecord::parse_json(&txt)
        .ok_or_else(|| format!("corrupt manifest at {marker_path}"))?;
    if rec.id != recipe.id {
        return Err(format!("manifest id mismatch: {} != {}", rec.id, recipe.id));
    }

    let primary_target = if recipe.id == "up-aside" {
        format!("{ASIDE_APP_DIR}/Aside.exe")
    } else if recipe.id == "up-egolite" {
        format!("{EGOLITE_APP_DIR}/ego.exe")
    } else {
        format!("{install_dir}/{}", recipe.entry)
    };
    let fallback_target = format!("{install_dir}/{}", recipe.cache_filename);
    let found_path = if let Some(sz) = file_size_on_disk(&primary_target) {
        if sz == 0 {
            return Err(format!("entry binary is 0 bytes: {primary_target}"));
        }
        format!("{primary_target} ({})", format_bytes_human(sz))
    } else if let Some(sz) = file_size_on_disk(&fallback_target) {
        if sz == 0 {
            return Err(format!("installer binary is 0 bytes: {fallback_target}"));
        }
        format!("{fallback_target} ({})", format_bytes_human(sz))
    } else {
        return Err(format!(
            "installed target missing: expected {primary_target} or {fallback_target}"
        ));
    };

    Ok(format!(
        "OK: {} v{} | files={} | bytes={} | entry={}",
        rec.id,
        rec.version,
        rec.files,
        format_bytes_human(rec.bytes),
        found_path
    ))
}

/// Stack-safe iterative recursive directory deletion (never deep-recurses on 64 KiB stack).
pub fn remove_recipe_on_disk(recipe: &Recipe) -> Result<u32, String> {
    let root = format!("{UPSTREAM_ROOT}/{}", recipe.id);
    let mut removed_count = remove_dir_tree(&root);
    if recipe.id == "up-aside" {
        removed_count = removed_count.saturating_add(remove_dir_tree(ASIDE_APP_DIR));
    } else if recipe.id == "up-egolite" {
        removed_count = removed_count.saturating_add(remove_dir_tree(EGOLITE_APP_DIR));
        removed_count = removed_count.saturating_add(remove_dir_tree(LEGACY_EGOLITE_APP_DIR));
    }
    if removed_count == 0 {
        return Err(format!("nothing removed (directory {root} not found)"));
    }
    Ok(removed_count)
}

fn children_may_jit() -> bool {
    matches!(
        syscall::proc_ctl(abi::PROC_CTL_DYNCODE_GET, 0, 0, 0),
        Ok(info) if ((info as u64) & abi::DYNCODE_INFO_CHILD_JIT) != 0
    )
}

fn is_chromium_recipe(id: &str) -> bool {
    matches!(
        id,
        "up-aside" | "up-egolite" | "up-chrome" | "up-edge" | "up-brave" | "up-vscode" | "up-vscodium"
    )
}

fn ensure_win64_profile_dirs() {
    for dir in [
        "/home/AppData",
        "/home/AppData/Local",
        "/home/AppData/Roaming",
        "/home/tmp",
        "/home/Documents",
    ] {
        let _ = syscall::mkdir(dir.as_bytes());
    }
}

fn spawn_with_handles(
    bin_path: &str,
    cmdline: &str,
    cwd: &str,
    wait_exit: bool,
) -> Result<i32, String> {
    let mut handles = SpawnHandles::new();
    let mut info = HandleInfoWire::ZEROED;
    for fd in [
        0u32,
        1,
        2,
        GUI_CONNECTOR_FD,
        LAUNCH_CONNECTOR_FD,
        FD_NET_CONNECTOR,
        FD_AUDIO_CONNECTOR,
    ] {
        if syscall::handle_info(fd, &mut info).is_ok() {
            let idx = handles.count as usize;
            if idx < handles.entries.len() {
                handles.entries[idx] = SpawnHandleEntry {
                    parent_fd: fd,
                    child_fd: fd,
                    rights_mask: RIGHTS_SAME,
                    flags: 0,
                };
                handles.count += 1;
            }
        }
    }

    let mut spec = SpawnSpec::new(bin_path.as_ptr() as u64, bin_path.len() as u64);
    spec.flags = SPAWN_FLAG_HANDLES | SPAWN_FLAG_LONG_ARGS;
    if !wait_exit {
        spec.flags |= SPAWN_FLAG_BACKGROUND;
    }
    spec.args_ptr = cmdline.as_ptr() as u64;
    spec.args_len = cmdline.len() as u64;
    spec.cwd_ptr = cwd.as_ptr() as u64;
    spec.cwd_len = cwd.len() as u64;
    spec.ext_ptr = &handles as *const SpawnHandles as u64;

    let pid = userlib::proc::spawn_serialized(&spec)
        .map_err(|e| format!("spawn {bin_path} failed: {}", userlib::errno_name(e)))?;

    if wait_exit {
        match syscall::wait(pid) {
            Ok((_, code)) => Ok(code),
            Err(e) => Err(format!("wait failed: {}", userlib::errno_name(e))),
        }
    } else {
        Ok(0)
    }
}

pub fn launch_recipe_on_disk(
    recipe: &Recipe,
    extra_args: &[String],
    wait_exit: bool,
) -> Result<(String, i32), String> {
    ensure_win64_profile_dirs();
    let install_dir = format!("{UPSTREAM_ROOT}/{}", recipe.id);
    let primary_target = if recipe.id == "up-aside" {
        format!("{ASIDE_APP_DIR}/Aside.exe")
    } else if recipe.id == "up-egolite" {
        format!("{EGOLITE_APP_DIR}/ego.exe")
    } else {
        format!("{install_dir}/{}", recipe.entry)
    };
    let fallback_target = format!("{install_dir}/{}", recipe.cache_filename);

    let (bin, cmdline, cwd) = match recipe.runner {
        RunnerKind::RuntimeLib => {
            if file_size_on_disk(&primary_target).is_none() {
                return Err(format!("runtime library not installed ({primary_target} missing)"));
            }
            return Ok((
                format!(
                    "Runtime DLL pack installed at {install_dir} (entry: {primary_target})"
                ),
                0,
            ));
        }
        RunnerKind::MsiExec => {
            if file_size_on_disk(&primary_target).is_some() {
                let mut cmd = quote_windows_arg(&primary_target);
                append_args(&mut cmd, recipe.default_args, extra_args);
                ("/bin/peldr.elf", cmd, parent_of(&primary_target, &install_dir))
            } else if file_size_on_disk(&fallback_target).is_some() {
                let cmd = format!("/i {} /qn", quote_windows_arg(&fallback_target));
                ("/bin/msiexec.elf", cmd, install_dir.clone())
            } else {
                return Err(format!("MSI package not installed at {install_dir}"));
            }
        }
        RunnerKind::Node => {
            let node_exe = format!("{UPSTREAM_ROOT}/up-runtime-node/node-v22.14.0-win-x64/node.exe");
            if file_size_on_disk(&node_exe).is_none() {
                return Err(String::from(
                    "missing dependency up-runtime-node — install up-runtime-node first",
                ));
            }
            if file_size_on_disk(&primary_target).is_none() {
                return Err(format!("script not installed at {primary_target}"));
            }
            let mut cmd = format!(
                "{} {}",
                quote_windows_arg(&node_exe),
                quote_windows_arg(&primary_target)
            );
            append_args(&mut cmd, recipe.default_args, extra_args);
            ("/bin/peldr.elf", cmd, install_dir.clone())
        }
        RunnerKind::Python => {
            let py_exe = format!("{UPSTREAM_ROOT}/up-runtime-python/python.exe");
            if file_size_on_disk(&py_exe).is_none() {
                return Err(String::from(
                    "missing dependency up-runtime-python — install up-runtime-python first",
                ));
            }
            if file_size_on_disk(&primary_target).is_none() {
                return Err(format!("python package not installed at {primary_target}"));
            }
            let mut cmd = format!(
                "{} {}",
                quote_windows_arg(&py_exe),
                quote_windows_arg(&primary_target)
            );
            append_args(&mut cmd, recipe.default_args, extra_args);
            ("/bin/peldr.elf", cmd, install_dir.clone())
        }
        RunnerKind::Peldr => {
            // Special conveniences:
            // - `up-runtime-python uv ...` -> invoke bundled `uv.exe`
            // - `up-aside daemon` -> launch bundled `aside-daemon.exe` directly
            // - `up-aside` -> pre-start `aside-daemon.exe` detached (non-headless) & launch `Aside.exe`
            // - `up-egolite ego-browser|ego-browser-mcp ...` -> launch version-subdir CLI binary
            // - `up-egolite` -> launch `/home/AppData/Local/Programs/EgoLite/Application/ego.exe`
            let target = if recipe.id == "up-runtime-python"
                && extra_args.first().map(|s| s.as_str()) == Some("uv")
            {
                let uv_exe = format!("{install_dir}/uv.exe");
                if file_size_on_disk(&uv_exe).is_some() {
                    let mut cmd = quote_windows_arg(&uv_exe);
                    for a in &extra_args[1..] {
                        cmd.push(' ');
                        cmd.push_str(&quote_windows_arg(a));
                    }
                    let code = spawn_with_handles("/bin/peldr.elf", &cmd, &install_dir, wait_exit)?;
                    return Ok((format!("Launched /bin/peldr.elf {cmd} (exit={code})"), code));
                }
                primary_target.clone()
            } else if recipe.id == "up-aside"
                && extra_args.first().map(|s| s.as_str()) == Some("daemon")
            {
                let daemon_exe = find_version_subdir_binary(
                    ASIDE_APP_DIR,
                    "AsideDaemon/win-x64/aside-daemon.exe",
                )
                .ok_or_else(|| format!("missing aside-daemon.exe under {ASIDE_APP_DIR}"))?;
                let mut cmd = quote_windows_arg(&daemon_exe);
                for a in &extra_args[1..] {
                    cmd.push(' ');
                    cmd.push_str(&quote_windows_arg(a));
                }
                let code = spawn_with_handles(
                    "/bin/peldr.elf",
                    &cmd,
                    &parent_of(&daemon_exe, ASIDE_APP_DIR),
                    wait_exit,
                )?;
                return Ok((format!("Launched /bin/peldr.elf {cmd} (exit={code})"), code));
            } else if recipe.id == "up-egolite"
                && matches!(
                    extra_args.first().map(|s| s.as_str()),
                    Some("ego-browser") | Some("ego-browser-mcp")
                )
            {
                let exe_name = if extra_args[0] == "ego-browser-mcp" {
                    "ego-browser-mcp.exe"
                } else {
                    "ego-browser.exe"
                };
                let cli_exe = find_version_subdir_binary(EGOLITE_APP_DIR, exe_name)
                    .ok_or_else(|| format!("missing {exe_name} under {EGOLITE_APP_DIR}"))?;
                let mut cmd = quote_windows_arg(&cli_exe);
                for a in &extra_args[1..] {
                    cmd.push(' ');
                    cmd.push_str(&quote_windows_arg(a));
                }
                let code = spawn_with_handles(
                    "/bin/peldr.elf",
                    &cmd,
                    &parent_of(&cli_exe, EGOLITE_APP_DIR),
                    wait_exit,
                )?;
                return Ok((format!("Launched /bin/peldr.elf {cmd} (exit={code})"), code));
            } else if recipe.id == "up-aside"
                && file_size_on_disk(&format!("{ASIDE_APP_DIR}/Aside.exe")).is_some()
            {
                // Pre-start `aside-daemon.exe` detached for GUI sessions so `127.0.0.1:21420/health`
                // warms up without tripping Aside's 10s password-gate readiness timeout on DBT.
                let is_headless = extra_args.iter().any(|a| a.starts_with("--headless"));
                if !is_headless {
                    if let Some(daemon_exe) = find_version_subdir_binary(
                        ASIDE_APP_DIR,
                        "AsideDaemon/win-x64/aside-daemon.exe",
                    ) {
                        let dcmd = quote_windows_arg(&daemon_exe);
                        let _ = spawn_with_handles(
                            "/bin/peldr.elf",
                            &dcmd,
                            &parent_of(&daemon_exe, ASIDE_APP_DIR),
                            false,
                        );
                    }
                }
                format!("{ASIDE_APP_DIR}/Aside.exe")
            } else if recipe.id == "up-egolite"
                && file_size_on_disk(&format!("{EGOLITE_APP_DIR}/ego.exe")).is_some()
            {
                format!("{EGOLITE_APP_DIR}/ego.exe")
            } else if file_size_on_disk(&primary_target).is_some() {
                primary_target.clone()
            } else if file_size_on_disk(&fallback_target).is_some() {
                fallback_target.clone()
            } else {
                return Err(format!(
                    "not installed: missing {primary_target} (run `upget install {} --accept-license`)",
                    recipe.id
                ));
            };
            let mut cmd = quote_windows_arg(&target);
            // If user passed explicit extra_args, use those instead of default_args (e.g. `--version`),
            // except keep `--disable-gpu` / `--no-stdio-init` flags!
            if extra_args.is_empty() {
                append_args(&mut cmd, recipe.default_args, &[]);
            } else {
                if recipe.default_args.starts_with("--disable-gpu")
                    || recipe.default_args.starts_with("--no-stdio-init")
                {
                    append_args(&mut cmd, recipe.default_args, extra_args);
                } else {
                    append_args(&mut cmd, "", extra_args);
                }
            }
            if is_chromium_recipe(recipe.id) && !children_may_jit() && !cmd.contains("--js-flags") {
                cmd.push_str(" --js-flags=--jitless");
            }
            ("/bin/peldr.elf", cmd, parent_of(&target, &install_dir))
        }
    };

    let code = spawn_with_handles(bin, &cmdline, &cwd, wait_exit)?;
    Ok((format!("Launched {bin} {cmdline} (exit={code})"), code))
}

fn append_args(cmd: &mut String, default_args: &str, extra_args: &[String]) {
    if !default_args.is_empty() {
        cmd.push(' ');
        cmd.push_str(default_args);
    }
    for a in extra_args {
        cmd.push(' ');
        cmd.push_str(&quote_windows_arg(a));
    }
}

fn parent_of(path: &str, fallback: &str) -> String {
    match path.rfind('/') {
        Some(pos) if pos > 0 => String::from(&path[..pos]),
        _ => String::from(fallback),
    }
}

// ============================================================================
// Headless CLI Runner
// ============================================================================

pub fn run_cli(cmd: CliCommand) -> i32 {
    match cmd {
        CliCommand::Help => {
            stdout_str(
                "UpGet 0.6.0 — FreeModOS Official Upstream App Installer & Runtime Manager\n\
                 Zero-rehosting policy: downloads directly from official vendor HTTPS URLs.\n\n\
                 Usage:\n\
                   upget                                             Launch GUI studio\n\
                   upget list                                        List all 64 recipes & installed status\n\
                   upget info <id>                                   Show JSON recipe details\n\
                   upget resolve <id>                                Resolve live official download URL/SHA-256\n\
                   upget install <id> --accept-license [--local F]   Download, verify & install\n\
                   upget verify <id>                                 Verify installed files & manifest\n\
                   upget launch <id> [extra args...]                 Launch installed app via peldr/msiexec\n\
                   upget remove <id>                                 Remove /home/apps-upstream/<id>/\n",
            );
            0
        }
        CliCommand::Error(msg) => {
            stdout_str(&format!("UPGET: error: {msg}\n"));
            1
        }
        CliCommand::List { json } => {
            if json {
                stdout_str(&crate::catalog::catalog_to_json());
            } else {
                let mut st = UpgetState::new(None);
                scan_installed_state(&mut st);
                stdout_str(&st.format_cli_list());
            }
            0
        }
        CliCommand::Info { id } => match UpgetState::format_cli_info(&id) {
            Ok(js) => {
                stdout_str(&js);
                stdout_str("\n");
                0
            }
            Err(e) => {
                stdout_str(&format!("UPGET: error: {e}\n"));
                1
            }
        },
        CliCommand::Resolve { id } => {
            let Some(recipe) = find_recipe(&id) else {
                stdout_str(&format!("UPGET: error: unknown recipe id '{id}'\n"));
                return 1;
            };
            if recipe.pkg_kind == PackageKind::Omaha4Crx3 {
                match post_json_https(recipe.url, build_egolite_omaha4_request(), false)
                    .and_then(|raw| parse_omaha4_response(&raw))
                {
                    Ok(t) => {
                        stdout_str(&format!(
                            "UPGET: resolved id={} version={} sha256={} url={}\n",
                            recipe.id, t.version, t.sha256, t.url
                        ));
                        0
                    }
                    Err(e) => {
                        stdout_str(&format!("UPGET: resolve failed: {e}\n"));
                        7
                    }
                }
            } else {
                stdout_str(&format!(
                    "UPGET: resolved id={} version={} sha256={} url={}\n",
                    recipe.id, recipe.version, recipe.sha256, recipe.url
                ));
                0
            }
        }
        CliCommand::Install {
            id,
            accept_license,
            local_path,
        } => {
            let Some(recipe) = find_recipe(&id) else {
                stdout_str(&format!("UPGET: error: unknown recipe id '{id}'\n"));
                return 1;
            };
            if !accept_license {
                stdout_str(&format!(
                    "UPGET: license consent required for {} ({}, {})\n\
                     Official source: {}\n\
                     Re-run with: upget install {} --accept-license\n",
                    recipe.title, recipe.publisher, recipe.license, recipe.url, recipe.id
                ));
                return 2;
            }
            stdout_str(&format!(
                "UPGET: installing {} ({} v{}) from official publisher {}\n",
                recipe.id, recipe.title, recipe.version, recipe.publisher
            ));
            stdout_str(&format!("UPGET: url={}\n", recipe.url));
            let start_ns = syscall::clock_ns();
            let mut last_pct = 255u8;
            match install_recipe_on_disk(recipe, local_path.as_deref(), false, |p| {
                if p.pct != last_pct {
                    last_pct = p.pct;
                    let el_s = syscall::clock_ns().saturating_sub(start_ns) / 1_000_000_000;
                    stdout_str(&format!("UPGET: [{}% +{}s] {}\n", p.pct, el_s, p.label));
                }
            }) {
                Ok(rec) => {
                    stdout_str(&format!(
                        "UPGET: ok installed id={} version={} files={} bytes={} sha256={} dir={}/{}\n",
                        rec.id,
                        rec.version,
                        rec.files,
                        rec.bytes,
                        rec.sha256,
                        UPSTREAM_ROOT,
                        rec.id
                    ));
                    0
                }
                Err(e) => {
                    stdout_str(&format!("UPGET: error: {e}\n"));
                    3
                }
            }
        }
        CliCommand::Verify { id } => {
            let Some(recipe) = find_recipe(&id) else {
                stdout_str(&format!("UPGET: error: unknown recipe id '{id}'\n"));
                return 1;
            };
            match verify_recipe_on_disk(recipe) {
                Ok(summary) => {
                    stdout_str(&format!("UPGET: verify {summary}\n"));
                    0
                }
                Err(e) => {
                    stdout_str(&format!("UPGET: verify failed: {e}\n"));
                    4
                }
            }
        }
        CliCommand::Launch { id, extra_args } => {
            let Some(recipe) = find_recipe(&id) else {
                stdout_str(&format!("UPGET: error: unknown recipe id '{id}'\n"));
                return 1;
            };
            match launch_recipe_on_disk(recipe, &extra_args, true) {
                Ok((msg, code)) => {
                    stdout_str(&format!("UPGET: {msg}\n"));
                    code
                }
                Err(e) => {
                    stdout_str(&format!("UPGET: launch failed: {e}\n"));
                    5
                }
            }
        }
        CliCommand::Remove { id } => {
            let Some(recipe) = find_recipe(&id) else {
                stdout_str(&format!("UPGET: error: unknown recipe id '{id}'\n"));
                return 1;
            };
            match remove_recipe_on_disk(recipe) {
                Ok(n) => {
                    stdout_str(&format!(
                        "UPGET: removed {} ({n} filesystem entries deleted)\n",
                        recipe.id
                    ));
                    0
                }
                Err(e) => {
                    stdout_str(&format!("UPGET: remove failed: {e}\n"));
                    6
                }
            }
        }
        CliCommand::Gui { .. } => 0,
    }
}

pub fn index_of_recipe(id: &str) -> Option<usize> {
    find_recipe_index(id)
}
