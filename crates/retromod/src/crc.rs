//! Deterministic CRC32, ROM magic/header identification, and zero-destructive
//! IPS / BPS soft-patching (`no_std + alloc`, 100% original MIT).

use alloc::{format, string::String, vec, vec::Vec};

pub const MAX_PATCHED_ROM_BYTES: usize = 8 * 1024 * 1024;

/// IEEE 802.3 CRC32 (matches MAME, No-Intro, Redump, and BPS specifications).
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

pub fn format_crc32(crc: u32) -> String {
    format!("{:08X}", crc)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemKind {
    Chip8,
    GameBoy,
    Nes,
    SmsGg,
    Gba,
    Snes,
    MegaDrive,
    Arcade,
    Ps1Nds,
    Retro3D,
    Unknown,
}

impl SystemKind {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Chip8 => "CHIP-8",
            Self::GameBoy => "GB/GBC",
            Self::Nes => "NES",
            Self::SmsGg => "SMS/GG",
            Self::Gba => "GBA",
            Self::Snes => "SNES",
            Self::MegaDrive => "MD/GEN",
            Self::Arcade => "ARCADE",
            Self::Ps1Nds => "PS1/NDS",
            Self::Retro3D => "3D(App2)",
            Self::Unknown => "UNKNOWN",
        }
    }

    pub fn is_phase1_playable(self) -> bool {
        matches!(
            self,
            Self::Chip8
                | Self::GameBoy
                | Self::Nes
                | Self::SmsGg
                | Self::Gba
                | Self::Snes
        )
    }

    pub fn requires_3d_app(self) -> bool {
        matches!(self, Self::Retro3D)
    }
}

/// Detects console/arcade system from ROM magic bytes first, then filename extension.
pub fn detect_system(filename: &str, data: &[u8]) -> SystemKind {
    // 1. iNES / NES 2.0 magic header: "NES\x1a"
    if data.len() >= 16 && &data[0..4] == b"NES\x1a" {
        return SystemKind::Nes;
    }
    // 2. N64 ROM magic (big/byte-swapped/little-endian)
    if data.len() >= 4
        && matches!(
            &data[0..4],
            [0x80, 0x37, 0x12, 0x40] | [0x37, 0x80, 0x40, 0x12] | [0x40, 0x12, 0x37, 0x80]
        )
    {
        return SystemKind::Retro3D;
    }
    // 3. Game Boy / GBC header checksum validation at 0x0134..0x014D
    if data.len() >= 0x0150 {
        let mut hsum = 0u8;
        for &b in &data[0x0134..=0x014C] {
            hsum = hsum.wrapping_sub(b).wrapping_sub(1);
        }
        // Standard Nintendo logo first 4 bytes OR valid FreeModOS MIT GB marker (`FMOD`)
        let gb_logo = &data[0x0104..0x0108] == [0xCE, 0xED, 0x66, 0x66]
            || &data[0x0104..0x0108] == b"FMOD";
        if gb_logo && hsum == data[0x014D] {
            return SystemKind::GameBoy;
        }
    }
    // 3b. Sega Master System / Game Gear "TMR SEGA" header at 0x7FF0 / 0x3FF0
    if (data.len() >= 0x7FF8 && &data[0x7FF0..0x7FF8] == b"TMR SEGA")
        || (data.len() >= 0x3FF8 && &data[0x3FF0..0x3FF8] == b"TMR SEGA")
    {
        return SystemKind::SmsGg;
    }
    // 3c. GBA header complement checksum at 0xBD + fixed value 0x96 at 0xB2
    if data.len() >= 0xC0 && data[0xB2] == 0x96 {
        let mut chk = 0u8;
        for &b in &data[0xA0..=0xBC] {
            chk = chk.wrapping_sub(b);
        }
        chk = chk.wrapping_sub(0x19);
        if chk == data[0xBD] {
            return SystemKind::Gba;
        }
    }
    // 3d. SNES LoROM checksum + complement check at 0x7FDC..0x7FDF
    if data.len() >= 0x8000 {
        let off = if (data.len() % 1024) == 512 { 512 } else { 0 };
        if data.len() >= off + 0x7FE0 {
            let comp = u16::from_le_bytes([data[off + 0x7FDC], data[off + 0x7FDD]]);
            let sum = u16::from_le_bytes([data[off + 0x7FDE], data[off + 0x7FDF]]);
            if (comp ^ sum) == 0xFFFF && (comp != 0 || sum != 0) {
                return SystemKind::Snes;
            }
        }
    }
    // 4. Mega Drive / Genesis magic at 0x0100 ("SEGA")
    if data.len() >= 0x0110 && (&data[0x0100..0x0104] == b"SEGA" || &data[0x0101..0x0105] == b"SEGA")
    {
        return SystemKind::MegaDrive;
    }

    // 5. Extension fallback
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".ch8") || lower.ends_with(".sc8") || lower.ends_with(".xo8") {
        SystemKind::Chip8
    } else if lower.ends_with(".gb") || lower.ends_with(".gbc") {
        SystemKind::GameBoy
    } else if lower.ends_with(".nes") {
        SystemKind::Nes
    } else if lower.ends_with(".sms") || lower.ends_with(".gg") {
        SystemKind::SmsGg
    } else if lower.ends_with(".gba") {
        SystemKind::Gba
    } else if lower.ends_with(".sfc") || lower.ends_with(".smc") {
        SystemKind::Snes
    } else if lower.ends_with(".md") || lower.ends_with(".gen") {
        SystemKind::MegaDrive
    } else if lower.ends_with(".n64")
        || lower.ends_with(".z64")
        || lower.ends_with(".v64")
        || lower.ends_with(".iso")
        || lower.ends_with(".cso")
        || lower.ends_with(".rvz")
    {
        SystemKind::Retro3D
    } else if lower.ends_with(".nds") || lower.ends_with(".cue") || lower.ends_with(".pbp") {
        SystemKind::Ps1Nds
    } else if lower.ends_with(".zip") {
        SystemKind::Arcade
    } else {
        SystemKind::Unknown
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchError {
    BadHeader,
    Truncated,
    SourceCrcMismatch { expected: u32, actual: u32 },
    TargetCrcMismatch { expected: u32, actual: u32 },
    PatchCrcMismatch,
    OutputTooLarge,
    OutOfBounds,
}

impl PatchError {
    pub fn describe(&self) -> String {
        match self {
            Self::BadHeader => String::from("Patch header is neither IPS nor BPS1"),
            Self::Truncated => String::from("Patch file is truncated or corrupt"),
            Self::SourceCrcMismatch { expected, actual } => format!(
                "Source ROM CRC mismatch (expected {:08X}, got {:08X})",
                expected, actual
            ),
            Self::TargetCrcMismatch { expected, actual } => format!(
                "Patched output CRC mismatch (expected {:08X}, got {:08X})",
                expected, actual
            ),
            Self::PatchCrcMismatch => String::from("BPS patch footer CRC32 verification failed"),
            Self::OutputTooLarge => String::from("Patched ROM exceeds 8 MiB safety limit"),
            Self::OutOfBounds => String::from("Patch record references out-of-bounds offset"),
        }
    }
}

/// Applies either an `.ips` or `.bps` soft patch in memory without mutating the source ROM.
pub fn apply_soft_patch(rom: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    if patch.len() >= 5 && &patch[0..5] == b"PATCH" {
        apply_ips(rom, patch)
    } else if patch.len() >= 4 && &patch[0..4] == b"BPS1" {
        apply_bps(rom, patch)
    } else {
        Err(PatchError::BadHeader)
    }
}

/// Standard IPS soft-patcher (`PATCH` ... records ... `EOF` [+ optional 3-byte truncate]).
pub fn apply_ips(rom: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    if patch.len() < 8 || &patch[0..5] != b"PATCH" {
        return Err(PatchError::BadHeader);
    }
    let mut out = rom.to_vec();
    let mut pos = 5usize;
    while pos + 3 <= patch.len() {
        if &patch[pos..pos + 3] == b"EOF" {
            pos += 3;
            if pos + 3 == patch.len() {
                let trunc_len = ((patch[pos] as usize) << 16)
                    | ((patch[pos + 1] as usize) << 8)
                    | (patch[pos + 2] as usize);
                if trunc_len <= out.len() {
                    out.truncate(trunc_len);
                }
            }
            return Ok(out);
        }
        if pos + 5 > patch.len() {
            return Err(PatchError::Truncated);
        }
        let offset = ((patch[pos] as usize) << 16)
            | ((patch[pos + 1] as usize) << 8)
            | (patch[pos + 2] as usize);
        let size = ((patch[pos + 3] as usize) << 8) | (patch[pos + 4] as usize);
        pos += 5;

        if size == 0 {
            // RLE record: 2-byte count + 1-byte value
            if pos + 3 > patch.len() {
                return Err(PatchError::Truncated);
            }
            let rle_len = ((patch[pos] as usize) << 8) | (patch[pos + 1] as usize);
            let val = patch[pos + 2];
            pos += 3;
            let end = offset.checked_add(rle_len).ok_or(PatchError::OutOfBounds)?;
            if end > MAX_PATCHED_ROM_BYTES {
                return Err(PatchError::OutputTooLarge);
            }
            if end > out.len() {
                out.resize(end, 0);
            }
            for b in &mut out[offset..end] {
                *b = val;
            }
        } else {
            if pos + size > patch.len() {
                return Err(PatchError::Truncated);
            }
            let end = offset.checked_add(size).ok_or(PatchError::OutOfBounds)?;
            if end > MAX_PATCHED_ROM_BYTES {
                return Err(PatchError::OutputTooLarge);
            }
            if end > out.len() {
                out.resize(end, 0);
            }
            out[offset..end].copy_from_slice(&patch[pos..pos + size]);
            pos += size;
        }
    }
    Err(PatchError::Truncated)
}

fn bps_read_varint(data: &[u8], pos: &mut usize) -> Result<u64, PatchError> {
    let mut val = 0u64;
    let mut shift = 1u64;
    loop {
        if *pos >= data.len() {
            return Err(PatchError::Truncated);
        }
        let b = data[*pos];
        *pos += 1;
        val = val
            .checked_add(u64::from(b & 0x7F).saturating_mul(shift))
            .ok_or(PatchError::OutOfBounds)?;
        if (b & 0x80) != 0 {
            return Ok(val);
        }
        shift = shift.checked_shl(7).ok_or(PatchError::OutOfBounds)?;
        val = val.checked_add(shift).ok_or(PatchError::OutOfBounds)?;
    }
}

/// Complete Beat Patch System (`BPS1`) decoder with full source/target/patch CRC32 checks.
pub fn apply_bps(rom: &[u8], patch: &[u8]) -> Result<Vec<u8>, PatchError> {
    if patch.len() < 16 || &patch[0..4] != b"BPS1" {
        return Err(PatchError::BadHeader);
    }
    let footer_off = patch.len() - 12;
    let src_crc = u32::from_le_bytes([
        patch[footer_off],
        patch[footer_off + 1],
        patch[footer_off + 2],
        patch[footer_off + 3],
    ]);
    let dst_crc = u32::from_le_bytes([
        patch[footer_off + 4],
        patch[footer_off + 5],
        patch[footer_off + 6],
        patch[footer_off + 7],
    ]);
    let patch_crc = u32::from_le_bytes([
        patch[footer_off + 8],
        patch[footer_off + 9],
        patch[footer_off + 10],
        patch[footer_off + 11],
    ]);
    if crc32(&patch[..patch.len() - 4]) != patch_crc {
        return Err(PatchError::PatchCrcMismatch);
    }
    let actual_src = crc32(rom);
    if actual_src != src_crc {
        return Err(PatchError::SourceCrcMismatch {
            expected: src_crc,
            actual: actual_src,
        });
    }

    let mut pos = 4usize;
    let _src_size = bps_read_varint(patch, &mut pos)?;
    let dst_size = bps_read_varint(patch, &mut pos)? as usize;
    let meta_size = bps_read_varint(patch, &mut pos)? as usize;
    if dst_size > MAX_PATCHED_ROM_BYTES {
        return Err(PatchError::OutputTooLarge);
    }
    pos = pos.checked_add(meta_size).ok_or(PatchError::Truncated)?;
    if pos > footer_off {
        return Err(PatchError::Truncated);
    }

    let mut out = vec![0u8; dst_size];
    let mut out_off = 0usize;
    let mut src_rel = 0isize;
    let mut dst_rel = 0isize;

    while pos < footer_off {
        let cmd = bps_read_varint(patch, &mut pos)?;
        let action = cmd & 3;
        let len = ((cmd >> 2) + 1) as usize;
        if out_off.checked_add(len).map_or(true, |e| e > dst_size) {
            return Err(PatchError::OutOfBounds);
        }
        match action {
            0 => {
                // SourceRead
                for _ in 0..len {
                    if out_off >= rom.len() {
                        return Err(PatchError::OutOfBounds);
                    }
                    out[out_off] = rom[out_off];
                    out_off += 1;
                }
            }
            1 => {
                // TargetRead
                if pos.checked_add(len).map_or(true, |e| e > footer_off) {
                    return Err(PatchError::Truncated);
                }
                out[out_off..out_off + len].copy_from_slice(&patch[pos..pos + len]);
                pos += len;
                out_off += len;
            }
            2 => {
                // SourceCopy
                let delta = bps_read_varint(patch, &mut pos)?;
                let mag = (delta >> 1) as isize;
                src_rel += if (delta & 1) != 0 { -mag } else { mag };
                for _ in 0..len {
                    if src_rel < 0 || (src_rel as usize) >= rom.len() {
                        return Err(PatchError::OutOfBounds);
                    }
                    out[out_off] = rom[src_rel as usize];
                    out_off += 1;
                    src_rel += 1;
                }
            }
            _ => {
                // TargetCopy
                let delta = bps_read_varint(patch, &mut pos)?;
                let mag = (delta >> 1) as isize;
                dst_rel += if (delta & 1) != 0 { -mag } else { mag };
                for _ in 0..len {
                    if dst_rel < 0 || (dst_rel as usize) >= out_off {
                        return Err(PatchError::OutOfBounds);
                    }
                    out[out_off] = out[dst_rel as usize];
                    out_off += 1;
                    dst_rel += 1;
                }
            }
        }
    }

    let actual_dst = crc32(&out);
    if actual_dst != dst_crc {
        return Err(PatchError::TargetCrcMismatch {
            expected: dst_crc,
            actual: actual_dst,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_standard_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(format_crc32(0xCBF4_3926), "CBF43926");
    }

    #[test]
    fn ips_patch_and_rle_work() {
        let base = b"HELLO WORLD!".to_vec();
        // Patch offset 6..11 ("WORLD") -> "RETRO", then RLE '!' x 3 at offset 11
        let mut patch = Vec::new();
        patch.extend_from_slice(b"PATCH");
        patch.extend_from_slice(&[0, 0, 6, 0, 5]);
        patch.extend_from_slice(b"RETRO");
        patch.extend_from_slice(&[0, 0, 11, 0, 0, 0, 3, b'!']);
        patch.extend_from_slice(b"EOF");
        let out = apply_soft_patch(&base, &patch).unwrap();
        assert_eq!(out, b"HELLO RETRO!!!");
    }

    #[test]
    fn bps_rejects_wrong_source_crc() {
        let base = b"ABCD";
        let mut patch = b"BPS1".to_vec();
        patch.extend_from_slice(&[0x84, 0x84, 0x80]); // src=4, dst=4, meta=0
        patch.extend_from_slice(&[0x8C]); // SourceRead len=4
        // Wrong source CRC
        patch.extend_from_slice(&0x1234_5678u32.to_le_bytes());
        patch.extend_from_slice(&crc32(base).to_le_bytes());
        let pcrc = crc32(&patch);
        patch.extend_from_slice(&pcrc.to_le_bytes());
        let err = apply_soft_patch(base, &patch).unwrap_err();
        assert!(matches!(err, PatchError::SourceCrcMismatch { .. }));
    }

    #[test]
    fn detect_system_prefers_magic_over_extension() {
        let mut nes = vec![0u8; 32];
        nes[0..4].copy_from_slice(b"NES\x1a");
        assert_eq!(detect_system("mystery.bin", &nes), SystemKind::Nes);
        assert_eq!(detect_system("mario.z64", &[0x80, 0x37, 0x12, 0x40]), SystemKind::Retro3D);
        assert_eq!(detect_system("pong.ch8", &[0x00, 0xE0]), SystemKind::Chip8);
    }
}
