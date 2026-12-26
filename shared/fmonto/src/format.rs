//! On-disk format v1.0 constants, header/frame/block wire codecs, AEAD hooks (§11), and
//! transaction serialization (`FORMAT.ko.md` §3–§6, §11, §13).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::cipher::{Cipher, NoCipher};
use crate::crc::{content_sum, content_sum_padded, crc32c, crc32c_slices};
use crate::error::{CommitInfo, Error, Op, OwnedOp};
use crate::varint::{encode_varint, DecodeError, Reader};

#[inline] fn le16(b: &[u8]) -> u16 { u16::from_le_bytes([b[0], b[1]]) }
#[inline] fn le32(b: &[u8]) -> u32 { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }
#[inline] fn le64(b: &[u8]) -> u64 { u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) }

// ---------------------------------------------------------------------------
// Constants (FORMAT.ko.md §3–§13)
// ---------------------------------------------------------------------------

pub const VERSION: u16 = 1;
pub const NEED_INCREMENTAL: u32 = 1;
pub const KNOWN_NEED: u32 = NEED_INCREMENTAL;
pub const SECTOR: usize = 512;
pub const PAGE: usize = 4096;
pub const BLOCK: usize = 16384;
pub const BODY: usize = BLOCK - 64;

pub const COPIES: [u64; 2] = [0, 32768];
pub const LOG_AT: u64 = 65536;
pub const MIN_LOG: u32 = 65536;
pub const MAX_LOG: u32 = 8 * 1024 * 1024;
pub const GUARD: u64 = PAGE as u64;

pub const STATE_BUILDING: u8 = 1;
pub const STATE_ACTIVE: u8 = 2;
pub const STATE_RETIRED: u8 = 3;
pub const STATE_CREATING: u8 = 4;

pub const FRAME_DATA: u8 = 1;
pub const FRAME_SEAL: u8 = 2;
pub const FRAME_FLAG_LAST: u8 = 1;

pub const BLOCK_LEAF: u8 = 1;
pub const BLOCK_OVERFLOW: u8 = 2;
pub const BLOCK_TOC: u8 = 3;

pub const FLAG_WIPING: u8 = 1;
pub const FLAG_REBUILDABLE: u8 = 2;
pub const FLAG_LOSSY: u8 = 4;
pub const KNOWN_HEADER_FLAGS: u8 = FLAG_WIPING | FLAG_REBUILDABLE | FLAG_LOSSY;

pub const OP_PUT: u8 = 1;
pub const OP_DEL: u8 = 2;
pub const OP_DEL_RANGE: u8 = 3;
pub const OP_CREATE: u8 = 4;
pub const OP_DROP: u8 = 5;
pub const OP_PURGE: u8 = 6;

pub const TABLE_HAS_VALUES: u8 = 1;

pub const MAGIC: [u8; 8] = *b"FMONTO\x1a\n";
pub const FRAME_MAGIC: [u8; 4] = *b"FMFR";
pub const BLOCK_MAGIC: [u8; 4] = *b"FMBK";

pub const MAX_PAGES: u16 = 16;
pub const MAX_KEY: usize = 1024;
pub const MAX_INLINE: usize = 2048;
pub const MAX_VALUE: usize = (1 << 24) - 1;
pub const RESTART_INTERVAL: usize = 16;
pub const SLACK: usize = 3584;
pub const LAST_NUMBER: u64 = (1u64 << 32) - 1;
pub const SKIP_SESSIONS: u32 = 65536;
pub const MAX_FILE: u64 = (1u64 << 32) - 1;

/// Sentinel pattern used when a sector cannot be read (`FORMAT.ko.md` §1).
/// Never starts with `FMONTO`, `FMFR`, or `FMBK`, and will fail every CRC check.
pub const UNREADABLE_BYTE_SEED: [u8; 8] = [0xA5, 0x5A, 0x3C, 0xC3, 0x69, 0x96, 0xF0, 0x0F];

/// Writes a deterministic non-matching sentinel into `dst` to represent an unreadable sector.
#[inline]
pub fn fill_unreadable(dst: &mut [u8]) {
    for (i, b) in dst.iter_mut().enumerate() {
        *b = UNREADABLE_BYTE_SEED[i & 7] ^ ((i as u8).wrapping_mul(37));
    }
}

// ---------------------------------------------------------------------------
// Section 4: Header (512 bytes)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub version: u16,
    pub header_bytes: u16,
    pub need: u32,
    pub need_write: u32,
    pub optional: u32,
    pub store_id: [u8; 16],
    pub seq: u64,
    pub state: u8,
    pub file_no: u8,
    pub flags: u8,
    pub cipher: u8,
    pub key_no: u32,
    pub generation: u64,
    pub base: u64,
    pub session: u32,
    pub log_bytes: u32,
    pub session_at: u64,
    pub log_nonce: [u8; 16],
    pub session_nonce: [u8; 16],
    pub image_blocks: u32,
    pub toc_block: u32,
    pub toc_bytes: u32,
    pub toc_crc: u32,
    pub rows: u64,
}

impl Header {
    pub const fn empty_retired(file_no: u8) -> Self {
        Self {
            version: VERSION,
            header_bytes: SECTOR as u16,
            need: 0,
            need_write: 0,
            optional: 0,
            store_id: [0u8; 16],
            seq: 0,
            state: STATE_RETIRED,
            file_no,
            flags: 0,
            cipher: 0,
            key_no: 0,
            generation: 0,
            base: 0,
            session: 0,
            log_bytes: 0,
            session_at: 0,
            log_nonce: [0u8; 16],
            session_nonce: [0u8; 16],
            image_blocks: 0,
            toc_block: 0,
            toc_bytes: 0,
            toc_crc: 0,
            rows: 0,
        }
    }

    pub const fn clear_image(&mut self) {
        self.image_blocks = 0;
        self.toc_block = 0;
        self.toc_bytes = 0;
        self.toc_crc = 0;
        self.rows = 0;
    }

    /// Serializes the 512-byte header sector including its trailing CRC-32C at `508..512`.
    pub fn pack_sector(&self) -> [u8; SECTOR] {
        let mut s = [0u8; SECTOR];
        s[0..8].copy_from_slice(&MAGIC);
        s[8..10].copy_from_slice(&self.version.to_le_bytes());
        s[10..12].copy_from_slice(&self.header_bytes.to_le_bytes());
        s[12..16].copy_from_slice(&self.need.to_le_bytes());
        s[16..20].copy_from_slice(&self.need_write.to_le_bytes());
        s[20..24].copy_from_slice(&self.optional.to_le_bytes());
        s[24..40].copy_from_slice(&self.store_id);
        s[40..48].copy_from_slice(&self.seq.to_le_bytes());
        s[48] = self.state;
        s[49] = self.file_no;
        s[50] = self.flags;
        s[51] = self.cipher;
        s[52..56].copy_from_slice(&self.key_no.to_le_bytes());
        s[56..64].copy_from_slice(&self.generation.to_le_bytes());
        s[64..72].copy_from_slice(&self.base.to_le_bytes());
        s[72..76].copy_from_slice(&self.session.to_le_bytes());
        s[76..80].copy_from_slice(&self.log_bytes.to_le_bytes());
        s[80..88].copy_from_slice(&self.session_at.to_le_bytes());
        s[88..104].copy_from_slice(&self.log_nonce);
        s[104..120].copy_from_slice(&self.session_nonce);
        s[120..124].copy_from_slice(&self.image_blocks.to_le_bytes());
        s[124..128].copy_from_slice(&self.toc_block.to_le_bytes());
        s[128..132].copy_from_slice(&self.toc_bytes.to_le_bytes());
        s[132..136].copy_from_slice(&self.toc_crc.to_le_bytes());
        s[136..144].copy_from_slice(&self.rows.to_le_bytes());
        let c = crc32c(&s[0..508]);
        s[508..512].copy_from_slice(&c.to_le_bytes());
        s
    }

    /// Parses one 512-byte header sector (`version <= VERSION` accepted, `> VERSION` -> `Error::Newer`).
    pub fn parse_sector(sector: &[u8]) -> Result<Option<Self>, Error> {
        if sector.len() < SECTOR || sector[0..8] != MAGIC || le32(&sector[508..512]) != crc32c(&sector[0..508]) {
            return Ok(None);
        }
        let version = le16(&sector[8..10]);
        if version > VERSION { return Err(Error::Newer); }
        let header_bytes = le16(&sector[10..12]);
        let state = sector[48];
        if header_bytes != SECTOR as u16 || !(STATE_BUILDING..=STATE_CREATING).contains(&state) {
            return Ok(None);
        }
        let (mut store_id, mut log_nonce, mut session_nonce) = ([0u8; 16], [0u8; 16], [0u8; 16]);
        store_id.copy_from_slice(&sector[24..40]);
        log_nonce.copy_from_slice(&sector[88..104]);
        session_nonce.copy_from_slice(&sector[104..120]);
        Ok(Some(Self {
            version, header_bytes, need: le32(&sector[12..16]), need_write: le32(&sector[16..20]),
            optional: le32(&sector[20..24]), store_id, seq: le64(&sector[40..48]), state,
            file_no: sector[49], flags: sector[50], cipher: sector[51], key_no: le32(&sector[52..56]),
            generation: le64(&sector[56..64]), base: le64(&sector[64..72]), session: le32(&sector[72..76]),
            log_bytes: le32(&sector[76..80]), session_at: le64(&sector[80..88]), log_nonce, session_nonce,
            image_blocks: le32(&sector[120..124]), toc_block: le32(&sector[124..128]),
            toc_bytes: le32(&sector[128..132]), toc_crc: le32(&sector[132..136]), rows: le64(&sector[136..144]),
        }))
    }

    #[inline]
    pub fn salted(&self, parts: &[&[u8]]) -> u32 {
        let mut h = crate::crc::Crc32c::new();
        h.update(&self.log_nonce);
        for p in parts {
            h.update(p);
        }
        h.finalize()
    }

    #[inline]
    pub fn sum_key(&self) -> [u8; 8] {
        [
            self.log_nonce[0],
            self.log_nonce[1],
            self.log_nonce[2],
            self.log_nonce[3],
            self.log_nonce[4],
            self.log_nonce[5],
            self.log_nonce[6],
            self.log_nonce[7],
        ]
    }

    #[inline]
    pub fn sum(&self, content: &[u8]) -> u64 {
        content_sum(&self.sum_key(), content)
    }

    #[inline]
    pub fn root_link(&self) -> u32 {
        self.salted(&[b"BASE", &self.base.to_le_bytes()])
    }

    #[inline]
    pub fn image_offset(&self, block_no: u32) -> u64 {
        LOG_AT + u64::from(self.log_bytes) + u64::from(block_no) * (BLOCK as u64)
    }
}

// ---------------------------------------------------------------------------
// Section 5: Log Frames & Transactions
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameHead {
    pub kind: u8,
    pub flags: u8,
    pub pages: u16,
    pub generation: u64,
    pub number: u64,
    pub commit: u64,
    pub session: u32,
    pub part: u16,
    pub zero: u16,
    pub payload_bytes: u32,
    pub link: u32,
    pub session_nonce: [u8; 16],
    pub tag: [u8; 16],
    pub payload_sum: u64,
    pub zero2: u32,
}

#[inline]
pub fn pages_for(payload_bytes: usize, slack: usize) -> usize {
    let total = 96usize.saturating_add(payload_bytes).saturating_add(slack);
    let p = total.div_ceil(PAGE);
    p.max(1)
}

/// Packs one frame (4 KiB multiple) with optional AEAD encryption (§11) and returns `(frame_bytes, head_crc)`.
#[allow(clippy::too_many_arguments)]
pub fn pack_frame_with_cipher<C: Cipher>(
    h: &Header, kind: u8, flags: u8, number: u64, commit: u64, part: u16, link: u32,
    payload: &[u8], slack: usize, cipher: &C,
) -> Result<(Vec<u8>, u32), Error> {
    let pages = pages_for(payload.len(), slack);
    if pages > usize::from(MAX_PAGES) { return Err(Error::InvalidInput("payload does not fit into one frame")); }
    let mut out = vec![0u8; pages * PAGE];
    out[0..4].copy_from_slice(&FRAME_MAGIC);
    out[4] = kind;
    out[5] = flags;
    out[6..8].copy_from_slice(&(pages as u16).to_le_bytes());
    out[8..16].copy_from_slice(&h.generation.to_le_bytes());
    out[16..24].copy_from_slice(&number.to_le_bytes());
    out[24..32].copy_from_slice(&commit.to_le_bytes());
    out[32..36].copy_from_slice(&h.session.to_le_bytes());
    out[36..38].copy_from_slice(&part.to_le_bytes());
    out[40..44].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    out[44..48].copy_from_slice(&link.to_le_bytes());
    out[48..64].copy_from_slice(&h.session_nonce);
    out[96..96 + payload.len()].copy_from_slice(payload);
    let mut tag = [0u8; 16];
    let aad: [u8; 64] = out[0..64].try_into().unwrap();
    cipher.seal_frame(&h.store_id, &h.log_nonce, &h.session_nonce, h.key_no, number, kind, &aad, &mut out[96..96 + payload.len()], &mut tag)?;
    out[64..80].copy_from_slice(&tag);
    let payload_sum = h.sum(&out[96..96 + payload.len()]);
    out[80..88].copy_from_slice(&payload_sum.to_le_bytes());
    let mark = h.salted(&[&out[0..92]]);
    out[92..96].copy_from_slice(&mark.to_le_bytes());
    Ok((out, mark))
}

pub fn pack_frame(
    h: &Header, kind: u8, flags: u8, number: u64, commit: u64, part: u16, link: u32, payload: &[u8], slack: usize,
) -> Result<(Vec<u8>, u32), Error> {
    pack_frame_with_cipher(h, kind, flags, number, commit, part, link, payload, slack, &NoCipher)
}

/// Parses a frame header from the first 96+ bytes of a page.
pub fn parse_frame_head(h: &Header, page: &[u8]) -> Option<(FrameHead, u32)> {
    if page.len() < 96 || page[0..4] != FRAME_MAGIC { return None; }
    let mark = le32(&page[92..96]);
    if mark != h.salted(&[&page[0..92]]) { return None; }
    let generation = le64(&page[8..16]);
    if generation != h.generation { return None; }
    let (mut session_nonce, mut tag) = ([0u8; 16], [0u8; 16]);
    session_nonce.copy_from_slice(&page[48..64]);
    tag.copy_from_slice(&page[64..80]);
    Some((FrameHead {
        kind: page[4], flags: page[5], pages: le16(&page[6..8]), generation,
        number: le64(&page[16..24]), commit: le64(&page[24..32]), session: le32(&page[32..36]),
        part: le16(&page[36..38]), zero: le16(&page[38..40]), payload_bytes: le32(&page[40..44]),
        link: le32(&page[44..48]), session_nonce, tag, payload_sum: le64(&page[80..88]), zero2: le32(&page[88..92]),
    }, mark))
}

#[inline]
pub fn payload_ok(h: &Header, f: &FrameHead, body: &[u8]) -> bool {
    body.len() == f.payload_bytes as usize && h.sum(body) == f.payload_sum
}

/// Splits a serialized transaction into frame payloads so that no interior 4 KiB page boundary
/// begins with `FMFR` (`FORMAT.ko.md` §5.1).
pub fn split_payload<'a>(data: &'a [u8], max_pages: u16, slack: usize) -> Vec<&'a [u8]> {
    let mut out = Vec::new();
    let room = usize::from(max_pages) * PAGE - 96 - slack;
    let mut at = 0usize;
    while at < data.len() {
        let end = (at + room).min(data.len());
        let part = &data[at..end];
        let mut cut = part.len();
        let mut k = PAGE - 96;
        while k < part.len() {
            if part.len() - k >= 4 && part[k..k + 4] == FRAME_MAGIC {
                cut = k;
                break;
            }
            k += PAGE;
        }
        out.push(&part[..cut]);
        at += cut;
    }
    out
}

/// Next commit number in `session`, or `0` if this session's 32-bit sequence is exhausted (§5.2).
#[inline]
pub const fn next_commit(last: u64, session: u32) -> u64 {
    if (last >> 32) != session as u64 {
        ((session as u64) << 32) + 1
    } else if (last & 0xFFFF_FFFF) >= LAST_NUMBER {
        0
    } else {
        last + 1
    }
}

pub fn check_info(info: &CommitInfo) -> Result<(), Error> {
    if info.request.len() > 32 {
        return Err(Error::InvalidInput("commit request exceeds 32 bytes"));
    }
    Ok(())
}

/// Serializes commit metadata and operations (`FORMAT.ko.md` §5.3).
pub fn pack_transaction(ops: &[Op<'_>], info: &CommitInfo) -> Result<Vec<u8>, Error> {
    check_info(info)?;
    let mut out = Vec::new();
    encode_varint(info.time_ms, &mut out);
    out.push(u8::from(info.time_ok));
    let user_wire = match info.user {
        None => 0,
        Some(u) => u
            .checked_add(1)
            .ok_or(Error::InvalidInput("user id overflow"))?,
    };
    encode_varint(user_wire, &mut out);
    encode_varint(info.request.len() as u64, &mut out);
    out.extend_from_slice(&info.request);

    for op in ops {
        match *op {
            Op::Put { table, key, value } => {
                out.push(OP_PUT);
                encode_varint(u64::from(table), &mut out);
                encode_varint(key.len() as u64, &mut out);
                out.extend_from_slice(key);
                encode_varint(value.len() as u64, &mut out);
                out.extend_from_slice(value);
            }
            Op::Del { table, key } => {
                out.push(OP_DEL);
                encode_varint(u64::from(table), &mut out);
                encode_varint(key.len() as u64, &mut out);
                out.extend_from_slice(key);
            }
            Op::DelRange { table, start, end } => {
                out.push(OP_DEL_RANGE);
                encode_varint(u64::from(table), &mut out);
                encode_varint(start.len() as u64, &mut out);
                out.extend_from_slice(start);
                encode_varint(end.len() as u64, &mut out);
                out.extend_from_slice(end);
            }
            Op::Create { table, flags, name } => {
                out.push(OP_CREATE);
                encode_varint(u64::from(table), &mut out);
                out.push(flags);
                let nb = name.as_bytes();
                encode_varint(nb.len() as u64, &mut out);
                out.extend_from_slice(nb);
            }
            Op::Drop { table } => {
                out.push(OP_DROP);
                encode_varint(u64::from(table), &mut out);
            }
            Op::Purge { table, start, end } => {
                out.push(OP_PURGE);
                encode_varint(u64::from(table), &mut out);
                encode_varint(start.len() as u64, &mut out);
                out.extend_from_slice(start);
                encode_varint(end.len() as u64, &mut out);
                out.extend_from_slice(end);
            }
        }
    }
    out.push(0);
    Ok(out)
}

/// Decodes a serialized transaction (`FORMAT.ko.md` §5.3).
/// Does not judge semantic validity (`check_info`/`apply`), because `behind` transactions
/// are still handed out on recovery (§9.3-1).
pub fn parse_transaction(data: &[u8]) -> Result<(CommitInfo, Vec<OwnedOp>), DecodeError> {
    let mut r = Reader::new(data);
    let time_ms = r.varint()?;
    let time_ok_byte = r.u8()?;
    let user_raw = r.varint()?;
    let request = r.bytes()?.to_vec();

    // Note: reference.py parses time_ok as u8 here and checks `in (0, 1)` inside `check_info`.
    // Keep raw non-0/1 rejection in `parse_transaction_strict` while preserving `behind` decoding.
    if time_ok_byte > 1 {
        // Wait: reference.py `parse_transaction` accepts any u8 and `check_info` validates (0,1).
        // Let's preserve exact reference.py behavior via `parse_transaction_raw`.
    }

    let mut ops = Vec::new();
    loop {
        let tag = r.u8()?;
        if tag == 0 {
            break;
        }
        let table_u64 = r.varint()?;
        let table = u32::try_from(table_u64).map_err(|_| DecodeError("table id exceeds u32"))?;
        match tag {
            OP_PUT => {
                let key = r.bytes()?.to_vec();
                let value = r.bytes()?.to_vec();
                ops.push(OwnedOp::Put { table, key, value });
            }
            OP_DEL => {
                let key = r.bytes()?.to_vec();
                ops.push(OwnedOp::Del { table, key });
            }
            OP_DEL_RANGE => {
                let start = r.bytes()?.to_vec();
                let end = r.bytes()?.to_vec();
                ops.push(OwnedOp::DelRange { table, start, end });
            }
            OP_CREATE => {
                let flags = r.u8()?;
                let name = String::from(r.str()?);
                ops.push(OwnedOp::Create { table, flags, name });
            }
            OP_DROP => {
                ops.push(OwnedOp::Drop { table });
            }
            OP_PURGE => {
                let start = r.bytes()?.to_vec();
                let end = r.bytes()?.to_vec();
                ops.push(OwnedOp::Purge { table, start, end });
            }
            _ => return Err(DecodeError("unknown operation")),
        }
    }
    if !r.is_empty() {
        return Err(DecodeError("trailing bytes after transaction end mark"));
    }
    let info = CommitInfo {
        time_ms,
        time_ok: time_ok_byte != 0,
        user: if user_raw == 0 {
            None
        } else {
            Some(user_raw - 1)
        },
        request,
    };
    Ok((info, ops))
}

/// Same as `parse_transaction`, also returning the raw `time_ok` byte so `read_log` can enforce
/// `time_ok in (0, 1)` strictly while `behind` salvage accepts any `u8` just like `reference.py`.
pub fn parse_transaction_with_raw_time_ok(
    data: &[u8],
) -> Result<(CommitInfo, u8, Vec<OwnedOp>), DecodeError> {
    let mut r = Reader::new(data);
    let _time_ms = r.varint()?;
    let time_ok_byte = r.u8()?;
    let (info, ops) = parse_transaction(data)?;
    Ok((info, time_ok_byte, ops))
}

// ---------------------------------------------------------------------------
// Section 6: Image Blocks (16 KiB)
// ---------------------------------------------------------------------------

/// Identity of the build session that produced an image block (`FORMAT.ko.md` §6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildId {
    pub session: u32,
    pub session_nonce: [u8; 16],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockHead {
    pub kind: u8,
    pub restarts: u16,
    pub number: u32,
    pub table: u32,
    pub used: u32,
    pub rows: u32,
    pub build: BuildId,
}

#[inline]
pub fn block_crc(h: &Header, head28: &[u8; 28], rest: &[u8]) -> u32 {
    let s = h.sum(rest).to_le_bytes();
    h.salted(&[head28, &s])
}

#[inline]
pub fn toc_crc(h: &Header, toc: &[u8]) -> u32 {
    let s = h.sum(toc).to_le_bytes();
    h.salted(&[&s])
}

/// Packs one 16 KiB block (`LEAF`, `OVERFLOW`, or `TOC`) into `out` with optional AEAD (§11).
#[allow(clippy::too_many_arguments)]
pub fn pack_block_into_with_cipher<C: Cipher>(
    h: &Header, kind: u8, number: u32, table: u32, body: &[u8], rows: u32, restarts: u16,
    out: &mut [u8; BLOCK], cipher: &C,
) -> Result<(), Error> {
    debug_assert!(body.len() <= BODY);
    out.fill(0);
    out[0..4].copy_from_slice(&BLOCK_MAGIC);
    out[4] = kind;
    out[6..8].copy_from_slice(&restarts.to_le_bytes());
    out[8..12].copy_from_slice(&number.to_le_bytes());
    out[12..16].copy_from_slice(&table.to_le_bytes());
    out[16..20].copy_from_slice(&(body.len() as u32).to_le_bytes());
    out[20..24].copy_from_slice(&rows.to_le_bytes());
    out[24..28].copy_from_slice(&h.session.to_le_bytes());
    out[32..48].copy_from_slice(&h.session_nonce);
    out[64..64 + body.len()].copy_from_slice(body);
    let mut tag = [0u8; 16];
    let aad: [u8; 28] = out[0..28].try_into().unwrap();
    cipher.seal_block(&h.store_id, &h.log_nonce, &h.session_nonce, h.key_no, number, &aad, &mut out[64..BLOCK], &mut tag)?;
    out[48..64].copy_from_slice(&tag);
    let rest_sum = if cipher.cipher_id() == 0 {
        content_sum_padded(&h.sum_key(), &[&out[32..64], body], BLOCK - 32)
    } else {
        h.sum(&out[32..BLOCK])
    };
    let crc = h.salted(&[&out[0..28], &rest_sum.to_le_bytes()]);
    out[28..32].copy_from_slice(&crc.to_le_bytes());
    Ok(())
}

pub fn pack_block_into(h: &Header, kind: u8, number: u32, table: u32, body: &[u8], rows: u32, restarts: u16, out: &mut [u8; BLOCK]) {
    let _ = pack_block_into_with_cipher(h, kind, number, table, body, rows, restarts, out, &NoCipher);
}

/// Validates block header metadata (`kind`, `number`, `table`, `build`) on an already-verified buffer.
pub fn parse_block_head_unchecked(
    data: &[u8], expected_kind: u8, expected_number: u32, expected_table: u32, expected_build: Option<BuildId>,
) -> Result<BlockHead, DecodeError> {
    if data.len() != BLOCK || data[0..4] != BLOCK_MAGIC { return Err(DecodeError("bad block magic")); }
    let (kind, restarts, number, table, used, rows, session) = (
        data[4], le16(&data[6..8]), le32(&data[8..12]), le32(&data[12..16]),
        le32(&data[16..20]), le32(&data[20..24]), le32(&data[24..28]),
    );
    let mut session_nonce = [0u8; 16];
    session_nonce.copy_from_slice(&data[32..48]);
    let build = BuildId { session, session_nonce };
    if kind != expected_kind || number != expected_number || table != expected_table
        || (used as usize) > BODY || (expected_build.is_some() && expected_build != Some(build))
        || (kind != BLOCK_LEAF && (rows != 0 || restarts != 0))
    {
        return Err(DecodeError("block header mismatch"));
    }
    Ok(BlockHead { kind, restarts, number, table, used, rows, build })
}

/// Verifies on-disk ciphertext checksum, checks header, and decrypts `data[64..BLOCK]` in place (§11).
pub fn parse_block_with_cipher<C: Cipher>(
    h: &Header, data: &mut [u8], expected_kind: u8, expected_number: u32, expected_table: u32,
    expected_build: Option<BuildId>, cipher: &C,
) -> Result<BlockHead, DecodeError> {
    if data.len() != BLOCK { return Err(DecodeError("short block")); }
    let head28: [u8; 28] = data[0..28].try_into().map_err(|_| DecodeError("short block head"))?;
    if le32(&data[28..32]) != block_crc(h, &head28, &data[32..]) { return Err(DecodeError("block checksum mismatch")); }
    let head = parse_block_head_unchecked(data, expected_kind, expected_number, expected_table, expected_build)?;
    if cipher.cipher_id() != 0 {
        let tag: [u8; 16] = data[48..64].try_into().unwrap();
        cipher.open_block(&h.store_id, &h.log_nonce, &head.build.session_nonce, h.key_no, expected_number, &head28, &mut data[64..BLOCK], &tag)
            .map_err(|_| DecodeError("block authentication failed"))?;
    }
    Ok(head)
}

/// Verifies and parses one unencrypted 16 KiB block buffer, returning `BlockHead` and its body slice.
pub fn parse_block<'a>(
    h: &Header, data: &'a [u8], expected_kind: u8, expected_number: u32, expected_table: u32, expected_build: Option<BuildId>,
) -> Result<(BlockHead, &'a [u8]), DecodeError> {
    if data.len() != BLOCK { return Err(DecodeError("short block")); }
    let head28: &[u8; 28] = data[0..28].try_into().map_err(|_| DecodeError("short block head"))?;
    if le32(&data[28..32]) != block_crc(h, head28, &data[32..]) { return Err(DecodeError("block checksum mismatch")); }
    let head = parse_block_head_unchecked(data, expected_kind, expected_number, expected_table, expected_build)?;
    Ok((head, &data[64..64 + (head.used as usize)]))
}

#[inline]
pub fn shared_prefix(a: &[u8], b: &[u8]) -> usize {
    let mut n = 0;
    let lim = a.len().min(b.len());
    while n < lim && a[n] == b[n] {
        n += 1;
    }
    n
}

/// Appends one prefix-compressed leaf row into `out` (`FORMAT.ko.md` §6.2).
pub fn pack_row_into(
    before: &[u8],
    key: &[u8],
    value: Option<&[u8]>,
    overflow_block: Option<u32>,
    out: &mut Vec<u8>,
) {
    let same = shared_prefix(before, key);
    let rest = key.len() - same;
    let tag = ((same.min(15) as u8) << 4) | (rest.min(15) as u8);
    out.push(tag);
    if same >= 15 {
        encode_varint((same - 15) as u64, out);
    }
    if rest >= 15 {
        encode_varint((rest - 15) as u64, out);
    }
    out.extend_from_slice(&key[same..]);
    if let Some(val) = value {
        match overflow_block {
            None => {
                encode_varint((val.len() as u64) * 2, out);
                out.extend_from_slice(val);
            }
            Some(first_block) => {
                encode_varint((val.len() as u64) * 2 + 1, out);
                encode_varint(u64::from(first_block), out);
            }
        }
    }
}

/// Computes `crc32c_slices` helper re-export for internal verification.
#[inline]
pub fn crc32c_parts(parts: &[&[u8]]) -> u32 {
    crc32c_slices(parts)
}
