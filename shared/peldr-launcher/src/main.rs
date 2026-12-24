//! Universal thin FreeModOS ELF launcher for Track A Windows PE `.fmp` packages.
//!
//! `build_fmp.py` stamps the 512-byte `CONFIG_SLOT` inside `.rodata` (replacing `FMPLCFG0`
//! with `FMPLCFG1\nexe=/home/apps/<id>/app/<target>.exe\ncwd=/home/apps/<id>/app\n...`)
//! so every Track A package gets a verified, zero-contention launcher ELF without
//! recompiling Rust.
#![cfg_attr(all(target_arch = "x86_64", target_os = "none"), no_std)]
#![cfg_attr(all(target_arch = "x86_64", target_os = "none"), no_main)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

use alloc::string::String;

/// 512-byte patchable configuration slot. Starts with `FMPLCFG0` in the template ELF;
/// `build_fmp.py` patches it in-place with `FMPLCFG1\nexe=...\ncwd=...\nargs=...\n\0...`.
const SLOT_LEN: usize = 512;

#[used]
#[cfg_attr(target_os = "none", link_section = ".rodata")]
static CONFIG_SLOT: [u8; SLOT_LEN] = {
    let mut buf = [0u8; SLOT_LEN];
    let hdr = b"FMPLCFG0";
    let mut i = 0;
    while i < hdr.len() {
        buf[i] = hdr[i];
        i += 1;
    }
    buf
};

#[cfg(any(test, target_os = "none"))]
struct LaunchCfg {
    exe: String,
    cwd: String,
    default_args: String,
}

#[cfg(any(test, target_os = "none"))]
fn read_slot_volatile() -> [u8; SLOT_LEN] {
    let mut out = [0u8; SLOT_LEN];
    let base = core::ptr::addr_of!(CONFIG_SLOT) as *const u8;
    for (i, dst) in out.iter_mut().enumerate() {
        // SAFETY: `i < SLOT_LEN == CONFIG_SLOT.len()` and `CONFIG_SLOT` is valid static `.rodata`.
        // Volatile read prevents the compiler from constant-folding the pre-patch template bytes.
        *dst = unsafe { core::ptr::read_volatile(base.add(i)) };
    }
    out
}

#[cfg(any(test, target_os = "none"))]
fn parse_slot(slot: &[u8]) -> Option<LaunchCfg> {
    let end = slot.iter().position(|&b| b == 0).unwrap_or(slot.len());
    let text = core::str::from_utf8(&slot[..end]).ok()?;
    let mut lines = text.lines();
    if lines.next()? != "FMPLCFG1" {
        return None;
    }
    let mut exe = String::new();
    let mut cwd = String::from("/home");
    let mut default_args = String::new();
    for line in lines {
        if let Some(v) = line.strip_prefix("exe=") {
            exe = String::from(v.trim());
        } else if let Some(v) = line.strip_prefix("cwd=") {
            if !v.trim().is_empty() {
                cwd = String::from(v.trim());
            }
        } else if let Some(v) = line.strip_prefix("args=") {
            default_args = String::from(v.trim());
        }
    }
    if exe.is_empty() {
        return None;
    }
    Some(LaunchCfg { exe, cwd, default_args })
}

#[cfg(any(test, target_os = "none"))]
fn build_cmdline(cfg: &LaunchCfg, raw: &[u8]) -> Option<String> {
    use winshell_common::args::{command_args, quote_windows_arg};
    let mut cmd = String::from(cfg.exe.as_str());
    if !cfg.default_args.is_empty() {
        cmd.push(' ');
        cmd.push_str(&cfg.default_args);
    }
    if !raw.is_empty() {
        let args = command_args(core::str::from_utf8(raw).ok()?).ok()?;
        for word in args
            .iter()
            .map(|s| s.as_str())
            .filter(|s| !matches!(*s, "markers=0" | "markers=1"))
        {
            cmd.push(' ');
            cmd.push_str(&quote_windows_arg(word));
        }
    }
    Some(cmd)
}

#[cfg(test)]
#[test]
fn parses_patched_slot_and_builds_cmdline() {
    let raw = b"FMPLCFG1\nexe=/home/apps/sevenzip/app/7zfm.exe\ncwd=/home/apps/sevenzip/app\n\0";
    let cfg = parse_slot(raw).unwrap();
    assert_eq!(cfg.exe, "/home/apps/sevenzip/app/7zfm.exe");
    assert_eq!(cfg.cwd, "/home/apps/sevenzip/app");
    let cmd = build_cmdline(&cfg, br#"markers=1 "/home/test file.zip""#).unwrap();
    assert_eq!(cmd, r#"/home/apps/sevenzip/app/7zfm.exe "/home/test file.zip""#);
}

#[cfg(all(target_arch = "x86_64", target_os = "none"))]
mod app {
    use abi::{
        Errno, HandleInfoWire, SpawnHandleEntry, SpawnHandles, SpawnSpec, FD_AUDIO_CONNECTOR,
        FD_NET_CONNECTOR, RIGHTS_SAME, SPAWN_FLAG_BACKGROUND, SPAWN_FLAG_HANDLES,
        SPAWN_FLAG_LONG_ARGS,
    };
    use userlib::syscall;
    use winproto::{GUI_CONNECTOR_FD, LAUNCH_CONNECTOR_FD};

    const PELDR: &str = "/bin/peldr.elf";

    fn ensure_profile_dirs() {
        for dir in [
            &b"/home/AppData"[..],
            b"/home/AppData/Local",
            b"/home/AppData/Roaming",
            b"/home/tmp",
            b"/home/Documents",
        ] {
            match syscall::mkdir(dir) {
                Ok(()) | Err(Errno::EEXIST) => {}
                Err(_) => {}
            }
        }
    }

    pub fn main(args: &[u8]) -> i32 {
        ensure_profile_dirs();
        let slot = super::read_slot_volatile();
        let Some(cfg) = super::parse_slot(&slot) else {
            return 2;
        };
        let Some(cmd) = super::build_cmdline(&cfg, args) else {
            return 3;
        };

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

        let cwd = cfg.cwd.as_bytes();
        let mut spec = SpawnSpec::new(PELDR.as_ptr() as u64, PELDR.len() as u64);
        spec.flags = SPAWN_FLAG_BACKGROUND | SPAWN_FLAG_HANDLES | SPAWN_FLAG_LONG_ARGS;
        spec.args_ptr = cmd.as_ptr() as u64;
        spec.args_len = cmd.len() as u64;
        spec.cwd_ptr = cwd.as_ptr() as u64;
        spec.cwd_len = cwd.len() as u64;
        spec.ext_ptr = &handles as *const SpawnHandles as u64;

        let Ok(pid) = userlib::proc::spawn_serialized(&spec) else {
            return 1;
        };
        match syscall::wait(pid) {
            Ok((_, code)) => code,
            Err(_) => 0,
        }
    }

    userlib::entry!(main);
}

#[cfg(not(all(target_arch = "x86_64", target_os = "none")))]
fn main() {}
