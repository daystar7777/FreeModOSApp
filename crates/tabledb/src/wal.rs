//! Crash-safe CRC32C Write-Ahead Log (`TDBWAL01`) for TableDB v1.0.0.
//!
//! Pure `no_std + alloc`, zero floating-point arithmetic, zero external dependencies.
//! Every committed transaction appends a framed, CRC32C-verified WAL record so sudden power
//! loss or truncated tail writes never corrupt committed data: torn tail frames are cleanly
//! discarded during recovery while all prior committed transactions replay deterministically.

#![deny(clippy::float_arithmetic)]

use alloc::{string::String, vec::Vec};

pub const WAL_HEADER_MAGIC: &[u8; 8] = b"TDBWAL01";
pub const WAL_FRAME_MAGIC: &[u8; 4] = b"TFRM";
pub const WAL_FRAME_HDR_LEN: usize = 24; // 4 magic + 8 tx_id + 4 seq + 4 payload_len + 4 crc32c

/// Pure integer CRC32C (Castagnoli polynomial `0x82F63B78`).
pub fn crc32c(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0x82F6_3B78u32 & mask);
        }
    }
    !crc
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalFrame {
    pub tx_id: u64,
    pub seq: u32,
    pub statements: Vec<String>,
    pub crc32c: u32,
    pub byte_len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WalRecovery {
    pub frames: Vec<WalFrame>,
    pub valid_bytes: usize,
    pub discarded_tail_bytes: usize,
    pub torn_tail_detected: bool,
}

#[derive(Debug, Clone)]
pub struct WalState {
    pub next_seq: u32,
    pub frames_since_checkpoint: u32,
    pub total_wal_bytes: usize,
    pub checkpoints_completed: u32,
    pub last_recovery_replayed: u32,
    pub last_recovery_discarded: usize,
    pub buffer: Vec<u8>,
}

impl WalState {
    pub fn new() -> Self {
        let mut buffer = Vec::with_capacity(64);
        buffer.extend_from_slice(WAL_HEADER_MAGIC);
        Self {
            next_seq: 1,
            frames_since_checkpoint: 0,
            total_wal_bytes: buffer.len(),
            checkpoints_completed: 0,
            last_recovery_replayed: 0,
            last_recovery_discarded: 0,
            buffer,
        }
    }

    /// Encode and append a single committed transaction frame with CRC32C integrity protection.
    pub fn append_commit(&mut self, tx_id: u64, statements: &[String]) -> WalFrame {
        if self.buffer.len() < WAL_HEADER_MAGIC.len() {
            self.buffer.clear();
            self.buffer.extend_from_slice(WAL_HEADER_MAGIC);
        }
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);

        let mut payload = Vec::new();
        for (i, stmt) in statements.iter().enumerate() {
            if i > 0 {
                payload.push(0u8);
            }
            payload.extend_from_slice(stmt.as_bytes());
        }

        let mut crc_input = Vec::with_capacity(16 + payload.len());
        crc_input.extend_from_slice(&tx_id.to_le_bytes());
        crc_input.extend_from_slice(&seq.to_le_bytes());
        crc_input.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        crc_input.extend_from_slice(&payload);
        let sum = crc32c(&crc_input);

        let byte_len = WAL_FRAME_HDR_LEN + payload.len();
        self.buffer.reserve(byte_len);
        self.buffer.extend_from_slice(WAL_FRAME_MAGIC);
        self.buffer.extend_from_slice(&tx_id.to_le_bytes());
        self.buffer.extend_from_slice(&seq.to_le_bytes());
        self.buffer.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        self.buffer.extend_from_slice(&sum.to_le_bytes());
        self.buffer.extend_from_slice(&payload);

        self.frames_since_checkpoint = self.frames_since_checkpoint.saturating_add(1);
        self.total_wal_bytes = self.buffer.len();

        WalFrame {
            tx_id,
            seq,
            statements: statements.to_vec(),
            crc32c: sum,
            byte_len,
        }
    }

    /// Reset WAL buffer after a durable SQLite3 `.db` checkpoint flush.
    pub fn mark_checkpointed(&mut self) {
        self.buffer.clear();
        self.buffer.extend_from_slice(WAL_HEADER_MAGIC);
        self.frames_since_checkpoint = 0;
        self.total_wal_bytes = self.buffer.len();
        self.checkpoints_completed = self.checkpoints_completed.saturating_add(1);
    }

    /// Verify all frames currently in memory.
    pub fn verify(&self) -> Result<usize, &'static str> {
        let rec = recover_wal(&self.buffer)?;
        if rec.torn_tail_detected {
            return Err("WAL contains truncated or CRC-mismatched tail frame");
        }
        Ok(rec.frames.len())
    }
}

impl Default for WalState {
    fn default() -> Self {
        Self::new()
    }
}

/// Recover all valid CRC32C-verified transaction frames from a raw WAL byte slice.
/// Any truncated or bit-corrupted tail frame is discarded cleanly without failing prior commits.
pub fn recover_wal(bytes: &[u8]) -> Result<WalRecovery, &'static str> {
    if bytes.is_empty() {
        return Ok(WalRecovery {
            frames: Vec::new(),
            valid_bytes: 0,
            discarded_tail_bytes: 0,
            torn_tail_detected: false,
        });
    }
    if bytes.len() < WAL_HEADER_MAGIC.len() || &bytes[..8] != WAL_HEADER_MAGIC {
        return Err("Invalid TDBWAL01 header magic");
    }

    let mut frames = Vec::new();
    let mut pos = WAL_HEADER_MAGIC.len();
    let mut torn = false;

    while pos < bytes.len() {
        if pos + WAL_FRAME_HDR_LEN > bytes.len() {
            torn = true;
            break;
        }
        if &bytes[pos..pos + 4] != WAL_FRAME_MAGIC {
            torn = true;
            break;
        }
        let tx_id = u64::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
            bytes[pos + 8],
            bytes[pos + 9],
            bytes[pos + 10],
            bytes[pos + 11],
        ]);
        let seq = u32::from_le_bytes([
            bytes[pos + 12],
            bytes[pos + 13],
            bytes[pos + 14],
            bytes[pos + 15],
        ]);
        let payload_len = u32::from_le_bytes([
            bytes[pos + 16],
            bytes[pos + 17],
            bytes[pos + 18],
            bytes[pos + 19],
        ]) as usize;
        let stored_crc = u32::from_le_bytes([
            bytes[pos + 20],
            bytes[pos + 21],
            bytes[pos + 22],
            bytes[pos + 23],
        ]);
        let Some(frame_end) = pos.checked_add(WAL_FRAME_HDR_LEN).and_then(|v| v.checked_add(payload_len)) else {
            torn = true;
            break;
        };
        if frame_end > bytes.len() {
            torn = true;
            break;
        }

        let payload = &bytes[pos + WAL_FRAME_HDR_LEN..frame_end];
        let mut crc_input = Vec::with_capacity(16 + payload.len());
        crc_input.extend_from_slice(&bytes[pos + 4..pos + 20]);
        crc_input.extend_from_slice(payload);
        let calc_crc = crc32c(&crc_input);
        if calc_crc != stored_crc {
            torn = true;
            break;
        }

        let mut statements = Vec::new();
        for part in payload.split(|&b| b == 0) {
            if !part.is_empty() {
                if let Ok(s) = core::str::from_utf8(part) {
                    statements.push(String::from(s));
                }
            }
        }
        frames.push(WalFrame {
            tx_id,
            seq,
            statements,
            crc32c: stored_crc,
            byte_len: WAL_FRAME_HDR_LEN + payload_len,
        });
        pos = frame_end;
    }

    Ok(WalRecovery {
        frames,
        valid_bytes: pos,
        discarded_tail_bytes: bytes.len().saturating_sub(pos),
        torn_tail_detected: torn,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn wal_roundtrip_and_torn_tail_recovery() {
        let mut wal = WalState::new();
        let f1 = wal.append_commit(
            1,
            &[String::from("INSERT INTO t VALUES (1, 'alpha')")],
        );
        let f2 = wal.append_commit(
            2,
            &[
                String::from("UPDATE t SET name = 'beta' WHERE id = 1"),
                String::from("INSERT INTO t VALUES (2, 'gamma')"),
            ],
        );
        assert_eq!(f1.seq, 1);
        assert_eq!(f2.seq, 2);
        assert_eq!(wal.verify(), Ok(2));

        // Simulate sudden power cut mid-3rd frame (truncated bytes)
        let mut torn = wal.buffer.clone();
        let full_before = torn.len();
        wal.append_commit(3, &[String::from("DELETE FROM t WHERE id = 2")]);
        torn.extend_from_slice(&wal.buffer[full_before..full_before + 15]);

        let rec = recover_wal(&torn).expect("recover torn WAL");
        assert!(rec.torn_tail_detected);
        assert_eq!(rec.frames.len(), 2);
        assert_eq!(rec.discarded_tail_bytes, 15);
        assert_eq!(rec.frames[1].statements.len(), 2);

        // Simulate single-bit corruption in frame 2 payload -> frame 1 survives intact
        let mut flipped = wal.buffer.clone();
        let last_idx = full_before - 2;
        flipped[last_idx] ^= 0x04;
        let rec2 = recover_wal(&flipped).expect("recover flipped WAL");
        assert!(rec2.torn_tail_detected);
        assert_eq!(rec2.frames.len(), 1);
        assert_eq!(rec2.frames[0].tx_id, 1);

        // Verify checkpoint truncates back to header only
        wal.mark_checkpointed();
        assert_eq!(wal.buffer.len(), 8);
        assert_eq!(wal.verify(), Ok(0));
    }

    #[test]
    fn crc32c_matches_known_rfc3720_vector() {
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
        assert_eq!(crc32c(&vec![0u8; 32]), 0x8A91_36AA);
    }
}
