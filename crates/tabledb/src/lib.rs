//! TableDB v1.0.0 Library Crate — SQLite3+ Bidirectional Multi-Page B-Tree Engine,
//! MVCC Multi-Connection Row Locking, MySQL SQL Compatibility, and TCP :3306 Wire Protocol v10.

#![cfg_attr(target_os = "none", no_std)]
#![forbid(unsafe_op_in_unsafe_fn)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

pub mod cli;
pub mod engine;
pub mod layout;
pub mod mvcc;
pub mod mysql_wire;
pub mod semantic;
pub mod session;
pub mod sql;
pub mod sql_parser;
pub mod sqlite_fmt;
pub mod wal;

#[cfg(target_os = "none")]
pub mod fs_os;
#[cfg(target_os = "none")]
pub mod net_os;
#[cfg(target_os = "none")]
pub mod ui;
