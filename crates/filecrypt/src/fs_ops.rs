//! Local filesystem extension trait (`FileOps`) adding `unlink_file` and entropy
//! sourcing on top of `studio_io::FsBackend` without modifying shared crates.

use alloc::string::String;
use studio_io::FsBackend;

/// Extension of `studio_io::FsBackend` adding safe file deletion for Secure Shred `-u`.
pub trait FileOps: FsBackend {
    fn unlink_file(&mut self, path: &str) -> Result<(), String>;
}

#[cfg(target_os = "none")]
impl FileOps for studio_io::NativeFs {
    fn unlink_file(&mut self, path: &str) -> Result<(), String> {
        use alloc::format;
        use userlib::syscall;
        syscall::unlink(path.as_bytes()).map_err(|e| format!("unlink: {}", userlib::errno_name(e)))
    }
}

#[cfg(not(target_os = "none"))]
impl FileOps for studio_io::MemoryFs {
    fn unlink_file(&mut self, path: &str) -> Result<(), String> {
        use alloc::format;
        if let Some(pos) = self.files.iter().position(|(p, _)| p == path) {
            self.files.remove(pos);
            Ok(())
        } else {
            Err(format!("File not found: {path}"))
        }
    }
}

/// Obtain 32 bytes of fresh entropy on bare-metal FreeModOS (`syscall::getrandom32`),
/// or deterministic test seed on host tests.
#[cfg(target_os = "none")]
pub fn platform_entropy_32(seq: u64) -> [u8; 32] {
    use userlib::syscall;
    if let Ok(bytes) = syscall::getrandom32() {
        return bytes;
    }
    let ns = syscall::clock_ns();
    let ticks = syscall::ticks();
    let mut buf = [0u8; 32];
    buf[0..8].copy_from_slice(&ns.to_le_bytes());
    buf[8..16].copy_from_slice(&ticks.to_le_bytes());
    buf[16..24].copy_from_slice(&seq.to_le_bytes());
    buf[24..32].copy_from_slice(b"FMCRSEED");
    crate::crypto::sha256(&buf)
}

#[cfg(not(target_os = "none"))]
pub fn platform_entropy_32(seq: u64) -> [u8; 32] {
    let mut buf = [0u8; 32];
    buf[0..8].copy_from_slice(&seq.to_le_bytes());
    buf[8..32].copy_from_slice(b"FILECRYPT-HOST-TEST-SEED");
    crate::crypto::sha256(&buf)
}
