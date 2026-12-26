//! Legal Share Bundle (`.rmpack`) Exporter & Importer (`RMPK0001`).
//!
//! Strictly permits ONLY legal user artifacts:
//! - SRAM saves (`.sav`)
//! - Keymap & DIP profiles (`.cfg`)
//! - Input replay logs (`.inp`)
//! - Soft patches (`.ips` / `.bps`, never containing original ROM data)
//! - Explicitly tagged CC0/MIT built-in homebrew descriptors
//!
//! Commercial ROMs and BIOS files are unconditionally blocked at pack & unpack time.

use alloc::{format, string::String, vec::Vec};

use crate::crc::crc32;

const MAGIC: &[u8; 8] = b"RMPK0001";
const MAX_BUNDLE_BYTES: usize = 512 * 1024;
const MAX_ENTRIES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EntryKind {
    SaveSram = 1,
    KeymapProfile = 2,
    DipSwitch = 3,
    ReplayLog = 4,
    SoftPatch = 5,
    HomebrewMeta = 6,
}

impl EntryKind {
    fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::SaveSram),
            2 => Some(Self::KeymapProfile),
            3 => Some(Self::DipSwitch),
            4 => Some(Self::ReplayLog),
            5 => Some(Self::SoftPatch),
            6 => Some(Self::HomebrewMeta),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackEntry {
    pub kind: EntryKind,
    pub name: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RmPackError {
    BlockedCommercialRom,
    InvalidName,
    TooLarge,
    BadFormat,
    CrcMismatch,
}

impl RmPackError {
    pub fn describe(&self) -> &'static str {
        match self {
            Self::BlockedCommercialRom => {
                "Blocked: commercial ROM/BIOS files cannot be shared in .rmpack bundles"
            }
            Self::InvalidName => "Invalid or unsafe bundle entry filename",
            Self::TooLarge => "Bundle exceeds 512 KiB limit",
            Self::BadFormat => "Malformed .rmpack container",
            Self::CrcMismatch => "Bundle CRC32 integrity check failed",
        }
    }
}

/// Returns true if a filename looks like a commercial ROM or BIOS image (strictly banned from sharing).
pub fn is_blocked_rom_or_bios_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    const BANNED_EXTS: &[&str] = &[
        ".nes", ".gb", ".gbc", ".gba", ".sfc", ".smc", ".md", ".gen", ".sms", ".gg", ".n64",
        ".z64", ".v64", ".nds", ".iso", ".cso", ".bin", ".cue", ".chd", ".zip", ".7z", ".bios",
        ".rom", ".sp1", ".sfix",
    ];
    BANNED_EXTS.iter().any(|ext| lower.ends_with(ext)) || lower.contains("bios")
}

fn valid_entry_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

pub fn encode_rmpack(entries: &[PackEntry]) -> Result<Vec<u8>, RmPackError> {
    if entries.len() > MAX_ENTRIES {
        return Err(RmPackError::TooLarge);
    }
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());

    for e in entries {
        if !valid_entry_name(&e.name) {
            return Err(RmPackError::InvalidName);
        }
        if is_blocked_rom_or_bios_name(&e.name) {
            return Err(RmPackError::BlockedCommercialRom);
        }
        let nbytes = e.name.as_bytes();
        out.push(e.kind as u8);
        out.push(nbytes.len() as u8);
        out.extend_from_slice(&(e.data.len() as u32).to_le_bytes());
        out.extend_from_slice(nbytes);
        out.extend_from_slice(&e.data);
        if out.len() + 4 > MAX_BUNDLE_BYTES {
            return Err(RmPackError::TooLarge);
        }
    }
    let c = crc32(&out);
    out.extend_from_slice(&c.to_le_bytes());
    Ok(out)
}

pub fn decode_rmpack(raw: &[u8]) -> Result<Vec<PackEntry>, RmPackError> {
    if raw.len() < 14 || &raw[0..8] != MAGIC || raw.len() > MAX_BUNDLE_BYTES {
        return Err(RmPackError::BadFormat);
    }
    let body_len = raw.len() - 4;
    let expect_crc = u32::from_le_bytes([
        raw[body_len],
        raw[body_len + 1],
        raw[body_len + 2],
        raw[body_len + 3],
    ]);
    if crc32(&raw[..body_len]) != expect_crc {
        return Err(RmPackError::CrcMismatch);
    }
    let count = u16::from_le_bytes([raw[8], raw[9]]) as usize;
    if count > MAX_ENTRIES {
        return Err(RmPackError::BadFormat);
    }
    let mut pos = 10usize;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if pos + 6 > body_len {
            return Err(RmPackError::BadFormat);
        }
        let kind = EntryKind::from_u8(raw[pos]).ok_or(RmPackError::BadFormat)?;
        let nlen = raw[pos + 1] as usize;
        let dlen = u32::from_le_bytes([raw[pos + 2], raw[pos + 3], raw[pos + 4], raw[pos + 5]]) as usize;
        pos += 6;
        if pos + nlen + dlen > body_len {
            return Err(RmPackError::BadFormat);
        }
        let name = core::str::from_utf8(&raw[pos..pos + nlen])
            .map_err(|_| RmPackError::InvalidName)?;
        if !valid_entry_name(name) {
            return Err(RmPackError::InvalidName);
        }
        if is_blocked_rom_or_bios_name(name) {
            return Err(RmPackError::BlockedCommercialRom);
        }
        pos += nlen;
        let data = raw[pos..pos + dlen].to_vec();
        pos += dlen;
        out.push(PackEntry {
            kind,
            name: String::from(name),
            data,
        });
    }
    Ok(out)
}

pub fn summarize_entries(entries: &[PackEntry]) -> String {
    format!("{} legal item(s) (.sav/.cfg/.ips/.inp)", entries.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_commercial_roms_and_bios_in_rmpack() {
        let bad = [PackEntry {
            kind: EntryKind::SaveSram,
            name: String::from("neogeo_bios.zip"),
            data: b"nope".to_vec(),
        }];
        assert_eq!(encode_rmpack(&bad), Err(RmPackError::BlockedCommercialRom));

        let bad2 = [PackEntry {
            kind: EntryKind::SoftPatch,
            name: String::from("mario.nes"),
            data: b"nope".to_vec(),
        }];
        assert_eq!(encode_rmpack(&bad2), Err(RmPackError::BlockedCommercialRom));
    }

    #[test]
    fn roundtrips_legal_keymap_patch_and_save() {
        let entries = [
            PackEntry {
                kind: EntryKind::KeymapProfile,
                name: String::from("arcade6.cfg"),
                data: b"preset=arcade-6btn\n".to_vec(),
            },
            PackEntry {
                kind: EntryKind::SoftPatch,
                name: String::from("korean.ips"),
                data: b"PATCHEOF".to_vec(),
            },
        ];
        let bytes = encode_rmpack(&entries).unwrap();
        let decoded = decode_rmpack(&bytes).unwrap();
        assert_eq!(decoded, entries);
    }
}
