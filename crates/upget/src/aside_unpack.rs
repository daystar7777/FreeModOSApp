//! Low-RAM streaming extractor for the official Aside 2.0.2650.118 `mini_installer.exe`.
//!
//! Why this exists (matching FreeModOS `user/browser/src/aside.rs` & `aside_archive.rs`):
//! - Running Aside's `mini_installer.exe` directly triggers a system-wide Visual C++ runtime
//!   installer that FreeModOS's signature policy rejects on standard guests.
//! - Instead, after verifying the exact pinned `INSTALLER_SHA256` of `mini_installer.exe`,
//!   this module streams the pinned `CHROME.PACKED.7Z` BCJ2+LZMA resource directly from disk
//!   (without holding the 242 MiB `mini_installer.exe` in RAM!) into a verified `chrome.7z`
//!   (`ARCHIVE_SHA256`), then delegates to `sevenz::extract_copy_7z_at` to publish all 2,226
//!   files straight into `/home/AppData/Local/Aside/Application/`.

#![deny(clippy::float_arithmetic)]

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use lzma_rust2::filter::bcj2::Bcj2Reader;
use lzma_rust2::{LzmaReader, Read as LzmaRead};

use crate::archive::ReadSeek;

pub const ASIDE_INSTALLER_LEN: u64 = 242_748_720;
pub const ASIDE_INSTALLER_SHA256: &str =
    "5efcd7a2ee17d3da39c09ecb753a36c564697004903176b29ff2d3a8ed7f808f";
pub const ASIDE_ARCHIVE_LEN: u64 = 920_119_551;
pub const ASIDE_ARCHIVE_SHA256: &str =
    "f5bbf18da42007bb096dcfe9e1c3be8afd5059239cc0362dba3c043c984260d4";

const RESOURCE_OFFSET: u64 = 3_384_840;
const RESOURCE_LEN: u64 = 239_242_715;
const PACKED_HEADER: [u8; 32] = [
    0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c, 0x00, 0x04, 0x11, 0xd5, 0x5c, 0xe6, 0x2d, 0x8d, 0x42, 0x0e,
    0x00, 0x00, 0x00, 0x00, 0x8e, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x3f, 0x44, 0x9d,
];

const MAIN_PACKED_LEN: u64 = 222_093_059;
const RC_PACKED_LEN: u64 = 489_153;
const CALL_PACKED_LEN: u64 = 7_936_742;
const JUMP_PACKED_LEN: u64 =
    (RESOURCE_LEN - 142 - 32) - MAIN_PACKED_LEN - RC_PACKED_LEN - CALL_PACKED_LEN;

const MAIN_UNPACKED_LEN: u64 = 863_111_887;
const CALL_UNPACKED_LEN: u64 = 32_381_404;
const JUMP_UNPACKED_LEN: u64 = 24_626_260;

/// Buffered slice reader backed by any `ReadSeek` (64 KiB RAM per stream instead of 242 MiB!).
pub struct BufferedSliceReader<R: ReadSeek> {
    reader: R,
    pos: u64,
    end: u64,
    buf: Vec<u8>,
    buf_pos: usize,
    buf_len: usize,
}

impl<R: ReadSeek> BufferedSliceReader<R> {
    pub fn new(reader: R, start: u64, len: u64, chunk_cap: usize) -> Self {
        Self {
            reader,
            pos: start,
            end: start.saturating_add(len),
            buf: vec![0u8; chunk_cap.max(4096)],
            buf_pos: 0,
            buf_len: 0,
        }
    }
}

impl<R: ReadSeek> LzmaRead for BufferedSliceReader<R> {
    fn read(&mut self, out: &mut [u8]) -> lzma_rust2::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.buf_pos >= self.buf_len {
            if self.pos >= self.end {
                return Ok(0);
            }
            let want = ((self.end - self.pos) as usize).min(self.buf.len());
            let n = self
                .reader
                .read_at(self.pos, &mut self.buf[..want])
                .map_err(|_| lzma_rust2::Error::Other("disk read error while decoding Aside"))?;
            if n == 0 {
                return Ok(0);
            }
            self.pos = self.pos.saturating_add(n as u64);
            self.buf_pos = 0;
            self.buf_len = n;
        }
        let avail = self.buf_len - self.buf_pos;
        let take = avail.min(out.len());
        out[..take].copy_from_slice(&self.buf[self.buf_pos..self.buf_pos + take]);
        self.buf_pos += take;
        Ok(take)
    }
}

/// Fast in-RAM BCJ2+LZMA decoder for `mini_installer.exe` (matches FreeModOS
/// `user/browser/src/aside_archive.rs`: zero disk I/O during LZMA, direct `&[u8]` slices,
/// and single 128 MiB dictionary pre-allocation without 64->128 MiB heap growth).
pub fn decompress_aside_from_slice<W>(
    installer: &[u8],
    mut on_chunk: W,
) -> Result<(), String>
where
    W: FnMut(&[u8], u64) -> Result<(), String>,
{
    if installer.len() as u64 != ASIDE_INSTALLER_LEN {
        return Err(String::from("unexpected Aside mini_installer.exe size"));
    }
    let off = RESOURCE_OFFSET as usize;
    let rlen = RESOURCE_LEN as usize;
    let resource = &installer[off..off + rlen];
    if !resource.starts_with(&PACKED_HEADER) || installer.last() != Some(&0) {
        return Err(String::from("unexpected Aside CHROME.PACKED.7Z header"));
    }
    let packed = &resource[PACKED_HEADER.len()..rlen - 142];
    let (main, rest) = packed.split_at(MAIN_PACKED_LEN as usize);
    let (rc, rest) = rest.split_at(RC_PACKED_LEN as usize);
    let (call, jump) = rest.split_at(CALL_PACKED_LEN as usize);

    // Pre-allocate the 128 MiB main dictionary in one shot using the trailing zero byte as
    // initial literal context (identical to FreeModOS `aside_archive.rs`).
    let window = &installer[installer.len() - (1 << 27)..];
    let main_dec =
        LzmaReader::new_with_props(main, MAIN_UNPACKED_LEN, 0x5d, 1 << 27, Some(window))
            .map_err(|_| String::from("cannot initialize Aside main LZMA decoder"))?;
    let call_dec = LzmaReader::new_with_props(call, CALL_UNPACKED_LEN, 0x5d, 1 << 22, None)
        .map_err(|_| String::from("cannot initialize Aside call LZMA decoder"))?;
    let jump_dec = LzmaReader::new_with_props(jump, JUMP_UNPACKED_LEN, 0x5d, 1 << 22, None)
        .map_err(|_| String::from("cannot initialize Aside jump LZMA decoder"))?;

    let streams: Vec<Box<dyn LzmaRead + '_>> = vec![
        Box::new(main_dec),
        Box::new(call_dec),
        Box::new(jump_dec),
        Box::new(rc),
    ];

    let mut decoder = Bcj2Reader::new(streams, ASIDE_ARCHIVE_LEN);
    let mut buf = vec![0u8; 256 * 1024];
    let mut written = 0u64;
    while written < ASIDE_ARCHIVE_LEN {
        let take = ((ASIDE_ARCHIVE_LEN - written) as usize).min(buf.len());
        decoder
            .read_exact(&mut buf[..take])
            .map_err(|_| String::from("failed decompressing Aside BCJ2+LZMA archive"))?;
        written = written.saturating_add(take as u64);
        on_chunk(&buf[..take], written)?;
    }
    decoder
        .finish()
        .map_err(|_| String::from("Aside BCJ2+LZMA archive trailing data error"))?;
    Ok(())
}

/// Low-RAM fallback: streams the pinned BCJ2+LZMA `CHROME.PACKED.7Z` directly from disk
/// when the guest cannot spare 232 MiB contiguous RAM for `decompress_aside_from_slice`.
pub fn decompress_aside_packed_7z<R, F, W>(
    mut open_reader: F,
    mut on_chunk: W,
) -> Result<(), String>
where
    R: ReadSeek + 'static,
    F: FnMut() -> Result<R, String>,
    W: FnMut(&[u8], u64) -> Result<(), String>,
{
    let mut probe = open_reader()?;
    if probe.file_len() != ASIDE_INSTALLER_LEN {
        return Err(String::from("unexpected Aside mini_installer.exe size"));
    }
    let mut hdr = [0u8; 32];
    probe.read_exact_at(RESOURCE_OFFSET, &mut hdr)?;
    if hdr != PACKED_HEADER {
        return Err(String::from("unexpected Aside CHROME.PACKED.7Z header"));
    }
    let mut last_byte = [0u8; 1];
    probe.read_exact_at(ASIDE_INSTALLER_LEN - 1, &mut last_byte)?;
    if last_byte[0] != 0 {
        return Err(String::from("unexpected Aside trailer byte"));
    }
    drop(probe);

    let packed_base = RESOURCE_OFFSET + 32;
    let main_off = packed_base;
    let rc_off = main_off + MAIN_PACKED_LEN;
    let call_off = rc_off + RC_PACKED_LEN;
    let jump_off = call_off + CALL_PACKED_LEN;

    let main_src = BufferedSliceReader::new(open_reader()?, main_off, MAIN_PACKED_LEN, 128 * 1024);
    let call_src = BufferedSliceReader::new(open_reader()?, call_off, CALL_PACKED_LEN, 64 * 1024);
    let jump_src = BufferedSliceReader::new(open_reader()?, jump_off, JUMP_PACKED_LEN, 64 * 1024);
    let rc_src = BufferedSliceReader::new(open_reader()?, rc_off, RC_PACKED_LEN, 32 * 1024);

    let main_dec = LzmaReader::new_with_props(main_src, MAIN_UNPACKED_LEN, 0x5d, 1 << 27, None)
        .map_err(|_| String::from("cannot initialize Aside main LZMA decoder (increase RAM >= 512M)"))?;
    let call_dec = LzmaReader::new_with_props(call_src, CALL_UNPACKED_LEN, 0x5d, 1 << 22, None)
        .map_err(|_| String::from("cannot initialize Aside call LZMA decoder"))?;
    let jump_dec = LzmaReader::new_with_props(jump_src, JUMP_UNPACKED_LEN, 0x5d, 1 << 22, None)
        .map_err(|_| String::from("cannot initialize Aside jump LZMA decoder"))?;

    let streams: Vec<Box<dyn LzmaRead>> = vec![
        Box::new(main_dec),
        Box::new(call_dec),
        Box::new(jump_dec),
        Box::new(rc_src),
    ];

    let mut decoder = Bcj2Reader::new(streams, ASIDE_ARCHIVE_LEN);
    let mut buf = vec![0u8; 128 * 1024];
    let mut written = 0u64;
    while written < ASIDE_ARCHIVE_LEN {
        let take = ((ASIDE_ARCHIVE_LEN - written) as usize).min(buf.len());
        decoder
            .read_exact(&mut buf[..take])
            .map_err(|_| String::from("failed decompressing Aside BCJ2+LZMA archive"))?;
        written = written.saturating_add(take as u64);
        on_chunk(&buf[..take], written)?;
    }
    decoder
        .finish()
        .map_err(|_| String::from("Aside BCJ2+LZMA archive trailing data error"))?;
    Ok(())
}
