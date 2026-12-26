//! `agentherd` library — FreeModOS native multi-agent harness engine combining:
//! - Herdr-style semantic lane lifecycle (`WORKING / BLOCKED / DONE / IDLE`) & terminal cockpit
//! - OmO-style `UltraWork` DAG orchestration & Zero-Secret multi-model routing (`X-FMOS-Profile`)
//! - Orca-style workspace diff viewer, line-level review annotations & Send-to-Agent feedback
//! - Real `fmos-bus` (`agentbus`) & `fmmux` guest bridge + bidirectional CLI/semantic control
//! - Crash-safe `fmonto` v1.0 (`.FM0/.FM1` CRC32C) checkpoints, branch forking, JSON bundles & `.fmsave` bridge
#![cfg_attr(target_os = "none", no_std)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

pub mod cli;
#[cfg(target_os = "none")]
pub mod fmos_env;
pub mod layout;
pub mod model;
pub mod os_bridge;
pub mod semantic;
pub mod store;
