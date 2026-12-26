//! Guest OS & `fmos-bus` (`agentbus`) execution bridge.
//!
//! - On bare-metal FreeModOS (`target_os = "none"`), `NativeOsBridge` spawns real guest
//!   binaries (`/bin/fmos-bus.elf`, `/bin/sh.elf`, `/bin/git.elf`, `/bin/fmmux.elf`) with
//!   live kernel connector inheritance (`FD_NET_CONNECTOR`, `FD_AGENT_CONNECTOR`, etc.)
//!   and bounded non-blocking pipe capture (`<= 650 ms` so `OP_SEMANTIC_ACT` never stalls).
//! - On host unit tests, `MockOsBridge` records every invocation and returns deterministic
//!   outputs so every bus/shell/fmmux/snapshot scenario can be verified exhaustively.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub const FMOS_BUS_BIN: &str = "/bin/fmos-bus.elf";
pub const SH_BIN: &str = "/bin/sh.elf";
pub const GIT_BIN: &str = "/bin/git.elf";
pub const FMMUX_BIN: &str = "/bin/fmmux.elf";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CmdResult {
    pub exit_code: i32,
    pub output: String,
    pub live_os: bool,
}

impl CmdResult {
    pub fn ok(output: impl Into<String>, live_os: bool) -> Self {
        Self {
            exit_code: 0,
            output: output.into(),
            live_os,
        }
    }

    pub fn err(code: i32, output: impl Into<String>, live_os: bool) -> Self {
        Self {
            exit_code: code,
            output: output.into(),
            live_os,
        }
    }
}

/// Sanitize a single shell/bus argument so control bytes and command separators never leak.
pub fn sanitize_bus_arg(s: &str, max_len: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if (ch as u32) < 0x20 || ch == '\x7f' {
            continue;
        }
        if matches!(ch, '"' | '\'' | ';' | '|' | '&' | '`' | '$' | '\\' | '<' | '>') {
            out.push(' ');
            continue;
        }
        if out.len() + ch.len_utf8() > max_len {
            break;
        }
        out.push(ch);
    }
    String::from(out.trim())
}

pub trait OsBridge {
    fn exec_cmd(&mut self, bin: &str, args: &str, timeout_ms: u64) -> CmdResult;
    fn read_file(&self, path: &str) -> Result<String, String>;
    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String>;

    fn bus_whoami(&mut self) -> CmdResult {
        self.exec_cmd(FMOS_BUS_BIN, "whoami", 550)
    }

    fn bus_peers(&mut self) -> CmdResult {
        self.exec_cmd(FMOS_BUS_BIN, "peers", 550)
    }

    fn bus_send(&mut self, to: &str, topic: &str, body: &str) -> CmdResult {
        let to_s = sanitize_bus_arg(to, 48);
        let top_s = sanitize_bus_arg(topic, 48);
        let body_s = sanitize_bus_arg(body, 180);
        if to_s.is_empty() || top_s.is_empty() {
            return CmdResult::err(2, "bus_send: empty recipient or topic", false);
        }
        let args = format!("send {to_s} {top_s} \"{body_s}\"");
        self.exec_cmd(FMOS_BUS_BIN, &args, 600)
    }

    fn bus_recv_poll(&mut self) -> CmdResult {
        self.exec_cmd(FMOS_BUS_BIN, "recv --wait-ms 120", 450)
    }

    fn bus_tmux_ls(&mut self) -> CmdResult {
        self.exec_cmd(FMOS_BUS_BIN, "tmux ls", 550)
    }

    fn run_shell(&mut self, cmd: &str) -> CmdResult {
        let clean = sanitize_bus_arg(cmd, 180);
        if clean.is_empty() {
            return CmdResult::err(2, "empty shell command", false);
        }
        let args = format!("-c \"{clean}\"");
        self.exec_cmd(SH_BIN, &args, 650)
    }
}

/// Deterministic host-side bridge for integration tests & offline simulation.
#[derive(Default)]
pub struct MockOsBridge {
    pub bus_online: bool,
    pub whoami_name: String,
    pub peers: Vec<String>,
    pub calls: Vec<(String, String)>,
    pub files: Vec<(String, Vec<u8>)>,
    pub inbox: Vec<String>,
}

impl MockOsBridge {
    pub fn online_default() -> Self {
        Self {
            bus_online: true,
            whoami_name: String::from("guest-agentherd-01"),
            peers: alloc::vec![
                String::from("host"),
                String::from("worker-core"),
                String::from("worker-ui"),
                String::from("oracle-review"),
            ],
            calls: Vec::new(),
            files: Vec::new(),
            inbox: Vec::new(),
        }
    }
}

impl OsBridge for MockOsBridge {
    fn exec_cmd(&mut self, bin: &str, args: &str, _timeout_ms: u64) -> CmdResult {
        self.calls.push((String::from(bin), String::from(args)));
        if bin == FMOS_BUS_BIN {
            if !self.bus_online {
                return CmdResult::err(2, "fmos-bus: connector offline (local sandbox mode)", false);
            }
            if args == "whoami" {
                return CmdResult::ok(self.whoami_name.clone(), true);
            }
            if args == "peers" {
                return CmdResult::ok(self.peers.join("\n"), true);
            }
            if args.starts_with("send ") {
                return CmdResult::ok(format!("OK sent ({args})"), true);
            }
            if args.starts_with("recv") {
                if let Some(msg) = self.inbox.pop() {
                    return CmdResult::ok(msg, true);
                }
                return CmdResult::ok("", true);
            }
            if args.starts_with("tmux ls") {
                return CmdResult::ok("herd:0 [w1:p1 planner] [w2:p1 coder-a] [w3:p1 coder-b]", true);
            }
            return CmdResult::ok(format!("fmos-bus ok: {args}"), true);
        }
        if bin == SH_BIN {
            return CmdResult::ok(format!("$ {args}\nOK exit=0 (guest shell)"), true);
        }
        CmdResult::ok(format!("OK {bin} {args}"), true)
    }

    fn read_file(&self, path: &str) -> Result<String, String> {
        for (p, data) in &self.files {
            if p == path {
                return String::from_utf8(data.clone()).map_err(|_| String::from("non-utf8"));
            }
        }
        Err(format!("file not found: {path}"))
    }

    fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        for (p, existing) in &mut self.files {
            if p == path {
                *existing = data.to_vec();
                return Ok(());
            }
        }
        self.files.push((String::from(path), data.to_vec()));
        Ok(())
    }
}

#[cfg(target_os = "none")]
pub mod bare_metal {
    use abi::{
        Errno, HandleInfoWire, SpawnHandleEntry, SpawnHandles, SpawnSpec, WaitItem, WaitSpec,
        FD_AUDIO_CONNECTOR, FD_KERNEL_CONNECTOR, FD_NET_CONNECTOR, FD_PKG_CONNECTOR, O_CREAT,
        O_RDONLY, O_RDWR, O_TRUNC, PROC_CTL_POLL_EXIT, RIGHTS_SAME, SPAWN_FLAG_BACKGROUND,
        SPAWN_FLAG_HANDLES, SPAWN_FLAG_LONG_ARGS, WAIT_HUP, WAIT_READABLE,
    };
    use alloc::format;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;
    use userlib::syscall;

    use super::{CmdResult, OsBridge};

    const GUI_CONNECTOR_FD: u32 = 3;
    const AGENT_CONNECTOR_FD: u32 = 10;
    const UI_SEMANTIC_FD: u32 = 11;
    const MAX_CAPTURE_BYTES: usize = 8192;

    fn push_all_live_connectors(sh: &mut SpawnHandles) {
        let candidates: [u32; 7] = [
            FD_NET_CONNECTOR,
            AGENT_CONNECTOR_FD,
            FD_KERNEL_CONNECTOR,
            GUI_CONNECTOR_FD,
            FD_PKG_CONNECTOR,
            FD_AUDIO_CONNECTOR,
            UI_SEMANTIC_FD,
        ];
        let mut info = HandleInfoWire::ZEROED;
        for fd in candidates {
            if (sh.count as usize) >= sh.entries.len() {
                break;
            }
            if syscall::handle_info(fd, &mut info).is_ok() {
                let idx = sh.count as usize;
                sh.entries[idx] = SpawnHandleEntry {
                    parent_fd: fd,
                    child_fd: fd,
                    rights_mask: RIGHTS_SAME,
                    flags: 0,
                };
                sh.count += 1;
            }
        }
    }

    pub fn ensure_parent_dirs(path: &str) {
        let bytes = path.as_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'/' && i > 0 {
                let _ = syscall::mkdir(&bytes[..i]);
            }
        }
    }

    #[derive(Default)]
    pub struct NativeOsBridge;

    impl NativeOsBridge {
        pub fn new() -> Self {
            Self
        }
    }

    impl OsBridge for NativeOsBridge {
        fn exec_cmd(&mut self, bin_path: &str, args: &str, timeout_ms: u64) -> CmdResult {
            let Ok((out_r, out_w)) = syscall::pipe_create(0) else {
                return CmdResult::err(127, "pipe_create failed", true);
            };
            let Ok((in_r, in_w)) = syscall::pipe_create(0) else {
                let _ = syscall::close(out_r);
                let _ = syscall::close(out_w);
                return CmdResult::err(127, "stdin pipe_create failed", true);
            };
            let _ = syscall::close(in_w);

            let mut sh = SpawnHandles::new();
            sh.entries[0] = SpawnHandleEntry {
                parent_fd: in_r,
                child_fd: 0,
                rights_mask: RIGHTS_SAME,
                flags: 0,
            };
            sh.entries[1] = SpawnHandleEntry {
                parent_fd: out_w,
                child_fd: 1,
                rights_mask: RIGHTS_SAME,
                flags: 0,
            };
            sh.entries[2] = SpawnHandleEntry {
                parent_fd: out_w,
                child_fd: 2,
                rights_mask: RIGHTS_SAME,
                flags: 0,
            };
            sh.count = 3;
            push_all_live_connectors(&mut sh);

            let pb = bin_path.as_bytes();
            let ab = args.as_bytes();
            let cb = b"/home";
            let mut spec = SpawnSpec::new(pb.as_ptr() as u64, pb.len() as u64);
            spec.flags = SPAWN_FLAG_BACKGROUND | SPAWN_FLAG_HANDLES | SPAWN_FLAG_LONG_ARGS;
            if !ab.is_empty() {
                spec.args_ptr = ab.as_ptr() as u64;
                spec.args_len = ab.len() as u64;
            }
            spec.cwd_ptr = cb.as_ptr() as u64;
            spec.cwd_len = cb.len() as u64;
            spec.ext_ptr = &sh as *const SpawnHandles as u64;

            let spawned = syscall::spawn(&spec);
            let _ = syscall::close(in_r);
            let _ = syscall::close(out_w);

            let pid = match spawned {
                Ok(p) => p,
                Err(_) => {
                    let _ = syscall::close(out_r);
                    return CmdResult::err(127, format!("cannot spawn {bin_path}"), true);
                }
            };

            let deadline = syscall::ticks().saturating_add((timeout_ms / 10).max(8));
            let mut captured = Vec::new();
            let mut chunk = [0u8; 1024];
            let mut child_done = false;
            let mut child_code: i32 = 0;

            loop {
                let mut item = WaitItem::new(out_r, WAIT_READABLE);
                let ws = WaitSpec::new(&mut item as *mut WaitItem as u64, 1, 25_000_000);
                let _ = syscall::wait_any(&ws);
                if (item.revents & WAIT_READABLE) != 0 {
                    match syscall::read(out_r, &mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            if captured.len() < MAX_CAPTURE_BYTES {
                                let take = (MAX_CAPTURE_BYTES - captured.len()).min(n);
                                captured.extend_from_slice(&chunk[..take]);
                            }
                            continue;
                        }
                        Err(Errno::EAGAIN) | Err(Errno::EINTR) => {}
                        Err(_) => break,
                    }
                }
                if (item.revents & WAIT_HUP) != 0 {
                    break;
                }
                if !child_done {
                    if let Ok(rc) = syscall::proc_ctl(PROC_CTL_POLL_EXIT, pid as u64, 0, 0) {
                        if rc >= 0 {
                            child_done = true;
                            child_code = rc as i32;
                            // Give one quick pass to drain any remaining buffered pipe bytes
                            let mut drain = WaitItem::new(out_r, WAIT_READABLE);
                            let dws = WaitSpec::new(&mut drain as *mut WaitItem as u64, 1, 1_000_000);
                            let _ = syscall::wait_any(&dws);
                            if (drain.revents & WAIT_READABLE) == 0 {
                                break;
                            }
                            continue;
                        }
                    }
                }
                if syscall::ticks() >= deadline {
                    let _ = syscall::kill(pid);
                    break;
                }
            }
            let _ = syscall::close(out_r);
            if !child_done {
                if let Ok((_, rc)) = syscall::wait(pid) {
                    child_code = rc;
                }
            }
            let out_s = String::from_utf8_lossy(&captured).trim().into();
            CmdResult {
                exit_code: child_code,
                output: out_s,
                live_os: true,
            }
        }

        fn read_file(&self, path: &str) -> Result<String, String> {
            let fd = syscall::open(path.as_bytes(), O_RDONLY)
                .map_err(|_| format!("cannot open {path}"))?;
            let mut out = Vec::new();
            let mut buf = vec![0u8; 4096];
            loop {
                match syscall::read(fd, &mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if out.len().saturating_add(n) > 512 * 1024 {
                            let _ = syscall::close(fd);
                            return Err(String::from("file exceeds 512 KiB limit"));
                        }
                        out.extend_from_slice(&buf[..n]);
                    }
                    Err(_) => {
                        let _ = syscall::close(fd);
                        return Err(String::from("read error"));
                    }
                }
            }
            let _ = syscall::close(fd);
            String::from_utf8(out).map_err(|_| String::from("non-utf8 file"))
        }

        fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
            ensure_parent_dirs(path);
            let fd = syscall::open(path.as_bytes(), O_RDWR | O_CREAT | O_TRUNC)
                .map_err(|e| format!("open failed: {e:?}"))?;
            let mut off = 0usize;
            while off < data.len() {
                match syscall::write(fd, &data[off..]) {
                    Ok(0) => {
                        let _ = syscall::close(fd);
                        return Err(String::from("short write"));
                    }
                    Ok(n) => off += n,
                    Err(e) => {
                        let _ = syscall::close(fd);
                        return Err(format!("write failed: {e:?}"));
                    }
                }
            }
            let _ = syscall::close(fd);
            Ok(())
        }
    }
}
