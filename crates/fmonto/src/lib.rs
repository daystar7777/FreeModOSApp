//! `fmonto_app` library entry point — exposes pure `no_std + alloc` CLI, ontology GUI
//! view-model, layout geometry, and OS-native semantic UI tree for both bare-metal
//! FreeModOS (`x86_64-unknown-none`) and host `cargo test` verification.
#![cfg_attr(target_os = "none", no_std)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

pub mod cli;
#[cfg(target_os = "none")]
pub mod fmos_env;
pub mod layout;
pub mod model;
pub mod semantic;
