//! ShotCraft — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! CleanShot X-style Screenshot Annotator, Privacy Redactor & Presentation Mockup Studio.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod codec;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod model;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(all(test, not(target_os = "none")))]
mod tests;
