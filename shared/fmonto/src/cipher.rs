//! Authenticated encryption hook (`FORMAT.ko.md` §11).
//!
//! `NoCipher` (`cipher_id() == 0`) is a zero-overhead passthrough. Concrete AEAD ciphers
//! (e.g. HKDF-SHA256 + ChaCha20-Poly1305 in platform adapters) are
//! injected by callers so `shared/fmonto` stays zero-dependency `MIT OR Apache-2.0`.

use crate::error::Error;

/// Pluggable authenticated encryption for log frames and 16 KiB image blocks (`FORMAT.ko.md` §11).
pub trait Cipher {
    /// Wire identifier stored in `Header::cipher` (`0` = unencrypted, `1` = HKDF-SHA256 + ChaCha20-Poly1305).
    fn cipher_id(&self) -> u8;

    /// Active key generation number written into `Header::key_no` (`0` when unencrypted).
    #[inline]
    fn key_no(&self) -> u32 { 0 }

    #[allow(clippy::too_many_arguments)]
    fn seal_frame(
        &self, store_id: &[u8; 16], log_nonce: &[u8; 16], session_nonce: &[u8; 16],
        key_no: u32, frame_number: u64, kind: u8, aad: &[u8],
        payload: &mut [u8], tag: &mut [u8; 16],
    ) -> Result<(), Error>;

    #[allow(clippy::too_many_arguments)]
    fn open_frame(
        &self, store_id: &[u8; 16], log_nonce: &[u8; 16], session_nonce: &[u8; 16],
        key_no: u32, frame_number: u64, kind: u8, aad: &[u8],
        payload: &mut [u8], tag: &[u8; 16],
    ) -> Result<(), Error>;

    #[allow(clippy::too_many_arguments)]
    fn seal_block(
        &self, store_id: &[u8; 16], log_nonce: &[u8; 16], session_nonce: &[u8; 16],
        key_no: u32, block_number: u32, aad: &[u8],
        body: &mut [u8], tag: &mut [u8; 16],
    ) -> Result<(), Error>;

    #[allow(clippy::too_many_arguments)]
    fn open_block(
        &self, store_id: &[u8; 16], log_nonce: &[u8; 16], session_nonce: &[u8; 16],
        key_no: u32, block_number: u32, aad: &[u8],
        body: &mut [u8], tag: &[u8; 16],
    ) -> Result<(), Error>;
}

/// Zero-overhead passthrough cipher (`cipher_id = 0`, all tags zero).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoCipher;

impl Cipher for NoCipher {
    #[inline] fn cipher_id(&self) -> u8 { 0 }
    #[inline]
    fn seal_frame(&self, _: &[u8; 16], _: &[u8; 16], _: &[u8; 16], _: u32, _: u64, _: u8, _: &[u8], _: &mut [u8], tag: &mut [u8; 16]) -> Result<(), Error> {
        *tag = [0u8; 16]; Ok(())
    }
    #[inline]
    fn open_frame(&self, _: &[u8; 16], _: &[u8; 16], _: &[u8; 16], _: u32, _: u64, _: u8, _: &[u8], _: &mut [u8], _: &[u8; 16]) -> Result<(), Error> { Ok(()) }
    #[inline]
    fn seal_block(&self, _: &[u8; 16], _: &[u8; 16], _: &[u8; 16], _: u32, _: u32, _: &[u8], _: &mut [u8], tag: &mut [u8; 16]) -> Result<(), Error> {
        *tag = [0u8; 16]; Ok(())
    }
    #[inline]
    fn open_block(&self, _: &[u8; 16], _: &[u8; 16], _: &[u8; 16], _: u32, _: u32, _: &[u8], _: &mut [u8], _: &[u8; 16]) -> Result<(), Error> { Ok(()) }
}
