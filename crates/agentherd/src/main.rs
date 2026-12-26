//! `agentherd.elf` — Dual-mode FreeModOS Multi-Agent Harness Cockpit (GUI + CLI).
//!
//! - Without arguments (or `--gui`): launches the native `uitk` + `app-semantic` cockpit GUI.
//! - With CLI subcommands (`status`, `lane`, `dag`, `bus`, `checkpoint`, `export`, `import`,
//!   `host-snapshot`, `version`, `help`): runs headless CLI for shell scripts & AI agents.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![deny(clippy::float_arithmetic)]
#![forbid(unsafe_op_in_unsafe_fn)]

extern crate alloc;

pub mod cli;
#[cfg(target_os = "none")]
mod fmos_env;
pub mod layout;
pub mod model;
pub mod os_bridge;
pub mod semantic;
pub mod store;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod bare_metal {
    use abi::FD_STDOUT;
    use alloc::string::String;
    use userlib::syscall as sys;

    use crate::cli::{exec_cli, split_args};
    use crate::fmos_env::FmosEnv;
    use crate::os_bridge::bare_metal::{ensure_parent_dirs, NativeOsBridge};

    pub fn entry_main(raw_args: &[u8]) -> i32 {
        let arg_str = core::str::from_utf8(raw_args).unwrap_or("").trim();
        let mut args = split_args(arg_str);
        if let Some(first) = args.first() {
            if first.ends_with("agentherd") || first.ends_with("agentherd.elf") {
                args.remove(0);
            }
        }
        if args.is_empty() || args.first().map(String::as_str) == Some("--gui") {
            return crate::ui::run_gui();
        }
        let mut bridge = NativeOsBridge::new();
        let (rc, out) = exec_cli(
            &args,
            |db| {
                ensure_parent_dirs(db);
                FmosEnv::new(db.as_bytes())
            },
            &mut bridge,
        );
        let _ = sys::write(FD_STDOUT, out.as_bytes());
        rc
    }

    userlib::entry!(entry_main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
