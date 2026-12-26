//! `fmonto.elf` — Dual-mode FreeModOS App Store Ontology DB & AI Agent Memory App.
//!
//! - Without arguments (or `--gui`): launches the native `uitk` + `app-semantic` desktop GUI.
//! - With CLI subcommands (`init`, `assert`, `agent-remember`, `agent-recall`, `search`,
//!   `scan`, `reach`, `explain`, `import`, `export`, `stats`, `verify`, `version`):
//!   runs headless CLI and exits with status 0/1.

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
pub mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod bare_metal {
    use abi::{FD_STDOUT, O_RDONLY};
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;
    use userlib::syscall as sys;

    use crate::cli::{exec_cli, split_args};
    use crate::fmos_env::FmosEnv;

    fn ensure_parent_dirs(db: &str) {
        let bytes = db.as_bytes();
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'/' && i > 0 {
                let _ = sys::mkdir(&bytes[..i]);
            }
        }
    }

    fn read_file_utf8(path: &str) -> Result<String, String> {
        let fd = sys::open(path.as_bytes(), O_RDONLY)
            .map_err(|_| String::from("cannot open file"))?;
        let mut out = Vec::new();
        let mut buf = vec![0u8; 4096];
        loop {
            match sys::read(fd, &mut buf) {
                Ok(0) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
                Err(_) => {
                    let _ = sys::close(fd);
                    return Err(String::from("read error"));
                }
            }
        }
        let _ = sys::close(fd);
        String::from_utf8(out).map_err(|_| String::from("non-utf8 input"))
    }

    pub fn entry_main(raw_args: &[u8]) -> i32 {
        let arg_str = core::str::from_utf8(raw_args).unwrap_or("").trim();
        let mut args = split_args(arg_str);
        if let Some(first) = args.first() {
            if first.ends_with("fmonto") || first.ends_with("fmonto.elf") {
                args.remove(0);
            }
        }
        if args.is_empty() || args.first().map(String::as_str) == Some("--gui") {
            return crate::ui::run_gui();
        }
        let (rc, out) = exec_cli(
            &args,
            |db| {
                ensure_parent_dirs(db);
                FmosEnv::new(db.as_bytes())
            },
            read_file_utf8,
        );
        let _ = sys::write(FD_STDOUT, out.as_bytes());
        rc
    }

    userlib::entry!(entry_main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
