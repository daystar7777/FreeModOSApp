//! KeyFlux v1.0.0 — 100% original pure-Rust (`no_std + alloc`, MIT, zero-float)
//! Redis RESP2/RESP3 compatible in-memory data store, TCP `:6379` wire server,
//! AOF + CRC32C snapshot persistence, 5-tab `uitk` + `app-semantic` Studio, and CLI.

#![cfg_attr(target_os = "none", no_std)]
#![forbid(unsafe_op_in_unsafe_fn)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

pub mod bitmap;
pub mod cli;
pub mod engine;
pub mod hll;
pub mod layout;
pub mod persist;
pub mod resp;
pub mod script;
pub mod semantic;
pub mod server;
pub mod store;
pub mod ui;
pub mod zset;

#[cfg(target_os = "none")]
pub mod fs_os;

#[cfg(target_os = "none")]
pub mod net_os;
