//! Genuine pure-Rust `no_std + alloc` binary disk & package image header inspector.
//!
//! Parses real on-disk binary headers without floating point or large stack frames:
//! - **QCOW2** (`QFI\xfb` magic, v2/v3, virtual size, cluster bits, backing file, crypt, snapshots)
//! - **FAT32 / VBR** (BPB OEM name, bytes/sector, sectors/cluster, volume label, total MiB, `0x55AA`)
//! - **GPT & MBR** partition tables (LBA 0 MBR entries + LBA 1 `EFI PART` GPT header & partition entries)
//! - **ELF64** (`\x7fELF`, class, endianness, machine x86_64/aarch64/riscv, entry point, program headers)
//! - **FreeModOS `.fmp` (`FMPK`)** package header (magic, v1/v2 format, file count, manifest preview, file list)

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Qcow2,
    Fat32Vbr,
    GptDisk,
    MbrDisk,
    Elf64,
    FmpkPackage,
    RawBinary,
}

impl ImageKind {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Qcow2 => "QCOW2",
            Self::Fat32Vbr => "FAT32 VBR",
            Self::GptDisk => "GPT + MBR",
            Self::MbrDisk => "MBR DISK",
            Self::Elf64 => "ELF64",
            Self::FmpkPackage => "FMPK .fmp",
            Self::RawBinary => "RAW BINARY",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleKind {
    Qcow2,
    Fat32,
    GptMbr,
    Elf64,
    Fmpk,
}

impl SampleKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Qcow2 => "QCOW2",
            Self::Fat32 => "FAT32",
            Self::GptMbr => "GPT/MBR",
            Self::Elf64 => "ELF64",
            Self::Fmpk => "FMPK",
        }
    }

    pub const fn sample_path(self) -> &'static str {
        match self {
            Self::Qcow2 => "sample://freemodos-dev.qcow2",
            Self::Fat32 => "sample://freemodos-slim.img",
            Self::GptMbr => "sample://freemodos-uefi-gpt.img",
            Self::Elf64 => "sample://bin/slim-guest.elf",
            Self::Fmpk => "sample://boxstudio-0.1.0.fmp",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Qcow2Info {
    pub version: u32,
    pub backing_file_offset: u64,
    pub backing_file_size: u32,
    pub backing_file: Option<String>,
    pub cluster_bits: u32,
    pub cluster_size: u64,
    pub virtual_size_bytes: u64,
    pub crypt_method: u32,
    pub l1_size: u32,
    pub l1_table_offset: u64,
    pub refcount_table_offset: u64,
    pub nb_snapshots: u32,
    pub incompatible_features: u64,
    pub compatible_features: u64,
    pub header_length: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fat32Info {
    pub oem_name: String,
    pub bytes_per_sector: u16,
    pub sectors_per_cluster: u8,
    pub reserved_sectors: u16,
    pub num_fats: u8,
    pub total_sectors: u32,
    pub fat_size_32: u32,
    pub root_cluster: u32,
    pub volume_serial: u32,
    pub volume_label: String,
    pub fs_type: String,
    pub boot_sig: u16,
    pub total_bytes: u64,
    pub total_mib: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MbrPartition {
    pub slot: u8,
    pub bootable: bool,
    pub part_type: u8,
    pub type_name: &'static str,
    pub lba_start: u32,
    pub sector_count: u32,
    pub size_mib: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MbrInfo {
    pub boot_sig: u16,
    pub disk_signature: u32,
    pub partitions: Vec<MbrPartition>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GptPartition {
    pub index: u32,
    pub type_guid: String,
    pub type_name: &'static str,
    pub first_lba: u64,
    pub last_lba: u64,
    pub sectors: u64,
    pub size_mib: u64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GptInfo {
    pub revision: u32,
    pub header_size: u32,
    pub my_lba: u64,
    pub alternate_lba: u64,
    pub first_usable_lba: u64,
    pub last_usable_lba: u64,
    pub disk_guid: String,
    pub part_entry_lba: u64,
    pub num_part_entries: u32,
    pub part_entry_size: u32,
    pub protective_mbr: Option<MbrInfo>,
    pub partitions: Vec<GptPartition>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElfPhdrSummary {
    pub p_type: u32,
    pub type_name: &'static str,
    pub flags: u32,
    pub vaddr: u64,
    pub memsz: u64,
    pub filesz: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Elf64Info {
    pub class_bits: u8,
    pub is_little_endian: bool,
    pub os_abi: u8,
    pub e_type: u16,
    pub type_name: &'static str,
    pub e_machine: u16,
    pub machine_name: &'static str,
    pub entry_point: u64,
    pub phoff: u64,
    pub shoff: u64,
    pub phentsize: u16,
    pub phnum: u16,
    pub shnum: u16,
    pub phdrs: Vec<ElfPhdrSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FmpkFileEntry {
    pub path: String,
    pub raw_size: u64,
    pub stored_size: u64,
    pub codec: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FmpkInfo {
    pub format_version: u16,
    pub file_count: u16,
    pub manifest_len: u32,
    pub pkg_id: String,
    pub pkg_version: String,
    pub pkg_name: String,
    pub pkg_kind: String,
    pub pkg_abi: String,
    pub pkg_entry: String,
    pub pkg_caps: String,
    pub manifest_preview: Vec<String>,
    pub files: Vec<FmpkFileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawInfo {
    pub magic_ascii: String,
    pub zero_pct: u32,
    pub printable_pct: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedImage {
    Qcow2(Qcow2Info),
    Fat32(Fat32Info),
    Gpt(GptInfo),
    Mbr(MbrInfo),
    Elf64(Elf64Info),
    Fmpk(FmpkInfo),
    Raw(RawInfo),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectionReport {
    pub source_path: String,
    pub file_size: u64,
    pub inspected_bytes: usize,
    pub kind: ImageKind,
    pub parsed: ParsedImage,
    pub headline: String,
    pub kv_rows: Vec<(String, String)>,
    pub hex_preview: Vec<String>,
    pub warnings: Vec<String>,
}

// ===========================================================================
// Low-level safe readers
// ===========================================================================

#[inline]
fn rd_u16_le(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn rd_u32_le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn rd_u64_le(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off + 8)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

#[inline]
fn rd_u16_be(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

#[inline]
fn rd_u32_be(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn rd_u64_be(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off + 8)?;
    Some(u64::from_be_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

fn ascii_trimmed(slice: &[u8]) -> String {
    let mut s = String::new();
    for &c in slice {
        if (0x20..=0x7E).contains(&c) {
            s.push(c as char);
        } else if c == 0 {
            break;
        }
    }
    String::from(s.trim())
}

pub fn format_bytes_human(bytes: u64) -> String {
    const GIB: u64 = 1024 * 1024 * 1024;
    const MIB: u64 = 1024 * 1024;
    const KIB: u64 = 1024;
    if bytes >= GIB {
        let whole = bytes / GIB;
        let tenths = ((bytes % GIB) * 10) / GIB;
        format!("{whole}.{tenths} GiB")
    } else if bytes >= MIB {
        let whole = bytes / MIB;
        let tenths = ((bytes % MIB) * 10) / MIB;
        format!("{whole}.{tenths} MiB")
    } else if bytes >= KIB {
        format!("{} KiB", bytes / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_hex_preview(data: &[u8], max_bytes: usize) -> Vec<String> {
    let n = data.len().min(max_bytes);
    let mut lines = Vec::new();
    let mut off = 0usize;
    while off < n {
        let end = (off + 16).min(n);
        let mut line = format!("{off:04X}: ");
        for i in 0..16 {
            if off + i < end {
                line.push_str(&format!("{:02X} ", data[off + i]));
            } else {
                line.push_str("   ");
            }
        }
        line.push('|');
        for &b in &data[off..end] {
            if (0x20..=0x7E).contains(&b) {
                line.push(b as char);
            } else {
                line.push('.');
            }
        }
        line.push('|');
        lines.push(line);
        off += 16;
    }
    if lines.is_empty() {
        lines.push(String::from("0000: <empty file>"));
    }
    lines
}

// ===========================================================================
// 1. QCOW2 Parser (Big-Endian)
// ===========================================================================

pub fn parse_qcow2(data: &[u8]) -> Option<Qcow2Info> {
    if data.len() < 72 || &data[0..4] != b"QFI\xfb" {
        return None;
    }
    let version = rd_u32_be(data, 4)?;
    if version != 2 && version != 3 {
        return None;
    }
    let backing_file_offset = rd_u64_be(data, 8)?;
    let backing_file_size = rd_u32_be(data, 16)?;
    let cluster_bits = rd_u32_be(data, 20)?;
    let virtual_size_bytes = rd_u64_be(data, 24)?;
    let crypt_method = rd_u32_be(data, 32)?;
    let l1_size = rd_u32_be(data, 36)?;
    let l1_table_offset = rd_u64_be(data, 40)?;
    let refcount_table_offset = rd_u64_be(data, 48)?;
    let nb_snapshots = rd_u32_be(data, 60)?;

    let cluster_size = if (9..=24).contains(&cluster_bits) {
        1u64 << cluster_bits
    } else {
        0
    };

    let backing_file = if backing_file_offset > 0 && backing_file_size > 0 {
        let start = backing_file_offset as usize;
        let len = (backing_file_size as usize).min(256);
        data.get(start..start.saturating_add(len))
            .map(|raw| String::from_utf8_lossy(raw).into_owned())
    } else {
        None
    };

    let (incompatible_features, compatible_features, header_length) =
        if version >= 3 && data.len() >= 104 {
            (
                rd_u64_be(data, 72).unwrap_or(0),
                rd_u64_be(data, 80).unwrap_or(0),
                rd_u32_be(data, 100).unwrap_or(104),
            )
        } else {
            (0, 0, 72)
        };

    Some(Qcow2Info {
        version,
        backing_file_offset,
        backing_file_size,
        backing_file,
        cluster_bits,
        cluster_size,
        virtual_size_bytes,
        crypt_method,
        l1_size,
        l1_table_offset,
        refcount_table_offset,
        nb_snapshots,
        incompatible_features,
        compatible_features,
        header_length,
    })
}

// ===========================================================================
// 2. FAT32 / VBR Parser
// ===========================================================================

pub fn parse_fat32_vbr(data: &[u8]) -> Option<Fat32Info> {
    if data.len() < 512 {
        return None;
    }
    let boot_sig = rd_u16_le(data, 510)?;
    if boot_sig != 0xAA55 {
        return None;
    }
    let jmp0 = data[0];
    if jmp0 != 0xEB && jmp0 != 0xE9 {
        return None;
    }
    let bytes_per_sector = rd_u16_le(data, 11)?;
    if !matches!(bytes_per_sector, 512 | 1024 | 2048 | 4096) {
        return None;
    }
    let sectors_per_cluster = data[13];
    if sectors_per_cluster == 0 || !sectors_per_cluster.is_power_of_two() {
        return None;
    }
    let reserved_sectors = rd_u16_le(data, 14)?;
    let num_fats = data[16];
    let root_entries = rd_u16_le(data, 17)?;
    let total_16 = rd_u16_le(data, 19)?;
    let fat_size_16 = rd_u16_le(data, 22)?;
    let total_32 = rd_u32_le(data, 32)?;
    let fat_size_32 = rd_u32_le(data, 36)?;
    let root_cluster = rd_u32_le(data, 44)?;

    let fs_type = ascii_trimmed(&data[82..90]);
    let looks_fat32 = (root_entries == 0 && fat_size_16 == 0 && fat_size_32 > 0)
        || fs_type.starts_with("FAT32");
    if !looks_fat32 || num_fats == 0 || reserved_sectors == 0 {
        return None;
    }

    let total_sectors = if total_32 != 0 {
        total_32
    } else {
        total_16 as u32
    };
    let total_bytes = (total_sectors as u64).saturating_mul(bytes_per_sector as u64);
    let total_mib = total_bytes / (1024 * 1024);

    let oem_name = ascii_trimmed(&data[3..11]);
    let volume_serial = rd_u32_le(data, 67).unwrap_or(0);
    let volume_label = ascii_trimmed(&data[71..82]);

    Some(Fat32Info {
        oem_name,
        bytes_per_sector,
        sectors_per_cluster,
        reserved_sectors,
        num_fats,
        total_sectors,
        fat_size_32,
        root_cluster,
        volume_serial,
        volume_label,
        fs_type: if fs_type.is_empty() {
            String::from("FAT32")
        } else {
            fs_type
        },
        boot_sig,
        total_bytes,
        total_mib,
    })
}

// ===========================================================================
// 3. MBR & GPT Partition Table Parsers
// ===========================================================================

fn mbr_type_name(code: u8) -> &'static str {
    match code {
        0x00 => "Empty",
        0x01 => "FAT12",
        0x04 | 0x06 | 0x0E => "FAT16",
        0x07 => "NTFS / exFAT",
        0x0B => "FAT32 (CHS)",
        0x0C => "FAT32 (LBA)",
        0x82 => "Linux Swap",
        0x83 => "Linux Filesystem",
        0xEE => "GPT Protective",
        0xEF => "EFI System (ESP)",
        _ => "Other Partition",
    }
}

pub fn parse_mbr(data: &[u8]) -> Option<MbrInfo> {
    if data.len() < 512 {
        return None;
    }
    let boot_sig = rd_u16_le(data, 510)?;
    if boot_sig != 0xAA55 {
        return None;
    }
    let disk_signature = rd_u32_le(data, 440).unwrap_or(0);
    let mut partitions = Vec::new();
    for slot in 0..4u8 {
        let base = 446 + (slot as usize) * 16;
        let boot_ind = data[base];
        let part_type = data[base + 4];
        let lba_start = rd_u32_le(data, base + 8).unwrap_or(0);
        let sector_count = rd_u32_le(data, base + 12).unwrap_or(0);
        if boot_ind != 0x00 && boot_ind != 0x80 {
            return None;
        }
        if part_type != 0 && sector_count > 0 {
            let size_mib = ((sector_count as u64) * 512) / (1024 * 1024);
            partitions.push(MbrPartition {
                slot: slot + 1,
                bootable: boot_ind == 0x80,
                part_type,
                type_name: mbr_type_name(part_type),
                lba_start,
                sector_count,
                size_mib,
            });
        }
    }
    if partitions.is_empty() {
        return None;
    }
    Some(MbrInfo {
        boot_sig,
        disk_signature,
        partitions,
    })
}

fn format_guid_mixed(raw: &[u8]) -> String {
    if raw.len() < 16 {
        return String::from("00000000-0000-0000-0000-000000000000");
    }
    let d1 = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
    let d2 = u16::from_le_bytes([raw[4], raw[5]]);
    let d3 = u16::from_le_bytes([raw[6], raw[7]]);
    format!(
        "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        d1, d2, d3, raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15]
    )
}

fn gpt_type_name(guid: &str) -> &'static str {
    match guid {
        "C12A7328-F81F-11D2-BA4B-00A0C93EC93B" => "EFI System (ESP)",
        "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7" => "Basic Data (FAT32/NTFS)",
        "0FC63DAF-8483-4772-8E79-3D69D8477DE4" => "Linux Filesystem",
        "0657FD6D-A4AB-43C4-84E5-0933C84B4F4F" => "Linux Swap",
        "21686148-6449-6E6F-744E-656564454649" => "BIOS Boot",
        _ => "Custom GPT Partition",
    }
}

fn decode_utf16le_label(raw: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    while i + 1 < raw.len() {
        let unit = u16::from_le_bytes([raw[i], raw[i + 1]]);
        i += 2;
        if unit == 0 {
            break;
        }
        if (0x20..=0x7E).contains(&unit) {
            out.push(unit as u8 as char);
        } else if let Some(ch) = char::from_u32(unit as u32) {
            out.push(ch);
        }
    }
    String::from(out.trim())
}

pub fn parse_gpt(data: &[u8]) -> Option<GptInfo> {
    if data.len() < 512 + 92 || &data[512..520] != b"EFI PART" {
        return None;
    }
    let hdr = &data[512..];
    let revision = rd_u32_le(hdr, 8)?;
    let header_size = rd_u32_le(hdr, 12)?;
    let my_lba = rd_u64_le(hdr, 24)?;
    let alternate_lba = rd_u64_le(hdr, 32)?;
    let first_usable_lba = rd_u64_le(hdr, 40)?;
    let last_usable_lba = rd_u64_le(hdr, 48)?;
    let disk_guid = format_guid_mixed(&hdr[56..72]);
    let part_entry_lba = rd_u64_le(hdr, 72)?;
    let num_part_entries = rd_u32_le(hdr, 80)?;
    let part_entry_size = rd_u32_le(hdr, 84)?;

    let protective_mbr = parse_mbr(data);
    let mut partitions = Vec::new();

    if part_entry_size >= 128 && part_entry_size <= 512 {
        let table_off = (part_entry_lba as usize).saturating_mul(512);
        let max_scan = (num_part_entries as usize).min(128);
        for idx in 0..max_scan {
            let off = table_off.saturating_add(idx.saturating_mul(part_entry_size as usize));
            let Some(ent) = data.get(off..off + 128) else {
                break;
            };
            if ent[0..16].iter().all(|&b| b == 0) {
                continue;
            }
            let type_guid = format_guid_mixed(&ent[0..16]);
            let first_lba = rd_u64_le(ent, 32).unwrap_or(0);
            let last_lba = rd_u64_le(ent, 40).unwrap_or(0);
            let sectors = if last_lba >= first_lba {
                last_lba - first_lba + 1
            } else {
                0
            };
            let size_mib = sectors.saturating_mul(512) / (1024 * 1024);
            let name = decode_utf16le_label(&ent[56..128]);
            let type_name = gpt_type_name(&type_guid);
            partitions.push(GptPartition {
                index: (idx + 1) as u32,
                type_guid,
                type_name,
                first_lba,
                last_lba,
                sectors,
                size_mib,
                name,
            });
            if partitions.len() >= 16 {
                break;
            }
        }
    }

    Some(GptInfo {
        revision,
        header_size,
        my_lba,
        alternate_lba,
        first_usable_lba,
        last_usable_lba,
        disk_guid,
        part_entry_lba,
        num_part_entries,
        part_entry_size,
        protective_mbr,
        partitions,
    })
}

// ===========================================================================
// 4. ELF64 Parser
// ===========================================================================

fn elf_type_name(t: u16) -> &'static str {
    match t {
        1 => "ET_REL (Relocatable)",
        2 => "ET_EXEC (Executable)",
        3 => "ET_DYN (Shared / PIE)",
        4 => "ET_CORE (Core Dump)",
        _ => "Unknown",
    }
}

fn elf_machine_name(m: u16) -> &'static str {
    match m {
        0x03 => "x86 (i386)",
        0x28 => "ARM",
        0x3E => "x86_64 (AMD64)",
        0xB7 => "AArch64 (ARM64)",
        0xF3 => "RISC-V",
        _ => "Other Arch",
    }
}

fn elf_phdr_type_name(pt: u32) -> &'static str {
    match pt {
        1 => "PT_LOAD",
        2 => "PT_DYNAMIC",
        3 => "PT_INTERP",
        4 => "PT_NOTE",
        6 => "PT_PHDR",
        7 => "PT_TLS",
        0x6474_E550 => "PT_GNU_EH_FRAME",
        0x6474_E551 => "PT_GNU_STACK",
        0x6474_E552 => "PT_GNU_RELRO",
        _ => "PT_OTHER",
    }
}

pub fn parse_elf64(data: &[u8]) -> Option<Elf64Info> {
    if data.len() < 64 || &data[0..4] != b"\x7fELF" {
        return None;
    }
    let class_bits = match data[4] {
        1 => 32,
        2 => 64,
        _ => return None,
    };
    let is_le = match data[5] {
        1 => true,
        2 => false,
        _ => return None,
    };
    let os_abi = data[7];
    let r16 = |off: usize| -> Option<u16> {
        if is_le { rd_u16_le(data, off) } else { rd_u16_be(data, off) }
    };
    let r32 = |off: usize| -> Option<u32> {
        if is_le { rd_u32_le(data, off) } else { rd_u32_be(data, off) }
    };
    let r64 = |off: usize| -> Option<u64> {
        if is_le { rd_u64_le(data, off) } else { rd_u64_be(data, off) }
    };

    let e_type = r16(16)?;
    let e_machine = r16(18)?;
    let (entry_point, phoff, shoff, phentsize, phnum, shnum) = if class_bits == 64 {
        (
            r64(24)?,
            r64(32)?,
            r64(40)?,
            r16(54)?,
            r16(56)?,
            r16(60)?,
        )
    } else {
        (
            r32(24)? as u64,
            r32(28)? as u64,
            r32(32)? as u64,
            r16(42)?,
            r16(44)?,
            r16(48)?,
        )
    };

    let mut phdrs = Vec::new();
    if class_bits == 64 && phentsize >= 56 && phoff > 0 {
        let count = (phnum as usize).min(16);
        for i in 0..count {
            let off = (phoff as usize).saturating_add(i.saturating_mul(phentsize as usize));
            if off + 56 > data.len() {
                break;
            }
            let p_type = r32(off).unwrap_or(0);
            let flags = r32(off + 4).unwrap_or(0);
            let vaddr = r64(off + 16).unwrap_or(0);
            let filesz = r64(off + 32).unwrap_or(0);
            let memsz = r64(off + 40).unwrap_or(0);
            phdrs.push(ElfPhdrSummary {
                p_type,
                type_name: elf_phdr_type_name(p_type),
                flags,
                vaddr,
                memsz,
                filesz,
            });
        }
    }

    Some(Elf64Info {
        class_bits,
        is_little_endian: is_le,
        os_abi,
        e_type,
        type_name: elf_type_name(e_type),
        e_machine,
        machine_name: elf_machine_name(e_machine),
        entry_point,
        phoff,
        shoff,
        phentsize,
        phnum,
        shnum,
        phdrs,
    })
}

// ===========================================================================
// 5. FreeModOS `.fmp` (FMPK) Package Header Parser
// ===========================================================================

pub fn parse_fmpk(data: &[u8]) -> Option<FmpkInfo> {
    if data.len() < 12 || &data[0..4] != b"FMPK" {
        return None;
    }
    let format_version = rd_u16_le(data, 4)?;
    if format_version != 1 && format_version != 2 {
        return None;
    }
    let file_count = rd_u16_le(data, 6)?;
    let manifest_len = rd_u32_le(data, 8)?;
    if manifest_len > 4096 {
        return None;
    }
    let m_end = 12usize.saturating_add(manifest_len as usize);
    if m_end > data.len() {
        return None;
    }
    let manifest_str = core::str::from_utf8(&data[12..m_end]).ok()?;

    let mut pkg_id = String::new();
    let mut pkg_version = String::new();
    let mut pkg_name = String::new();
    let mut pkg_kind = String::new();
    let mut pkg_abi = String::new();
    let mut pkg_entry = String::new();
    let mut pkg_caps = String::new();
    let mut manifest_preview = Vec::new();

    for raw_line in manifest_str.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if manifest_preview.len() < 10 {
            manifest_preview.push(String::from(line));
        }
        if let Some((k, v)) = line.split_once(' ') {
            let val = v.trim();
            match k {
                "id" => pkg_id = String::from(val),
                "version" => pkg_version = String::from(val),
                "name" => pkg_name = String::from(val),
                "kind" => pkg_kind = String::from(val),
                "abi" => pkg_abi = String::from(val),
                "entry" => pkg_entry = String::from(val),
                "caps" => pkg_caps = String::from(val),
                _ => {}
            }
        }
    }

    let mut files = Vec::new();
    let mut at = m_end;
    let entry_tail = if format_version == 2 { 49 } else { 40 };
    for _ in 0..(file_count as usize).min(64) {
        let Some(plen_u16) = rd_u16_le(data, at) else {
            break;
        };
        let plen = plen_u16 as usize;
        if plen == 0 || plen > 128 || at + 2 + plen + entry_tail > data.len() {
            break;
        }
        let path = String::from_utf8_lossy(&data[at + 2..at + 2 + plen]).into_owned();
        at += 2 + plen;
        let (raw_size, stored_size, codec) = if format_version == 2 {
            let rs = rd_u64_le(data, at).unwrap_or(0);
            let ss = rd_u64_le(data, at + 8).unwrap_or(0);
            let cd = data[at + 16];
            at += 49;
            (rs, ss, cd)
        } else {
            let rs = rd_u64_le(data, at).unwrap_or(0);
            at += 40;
            (rs, rs, 0)
        };
        files.push(FmpkFileEntry {
            path,
            raw_size,
            stored_size,
            codec,
        });
    }

    Some(FmpkInfo {
        format_version,
        file_count,
        manifest_len,
        pkg_id,
        pkg_version,
        pkg_name,
        pkg_kind,
        pkg_abi,
        pkg_entry,
        pkg_caps,
        manifest_preview,
        files,
    })
}

// ===========================================================================
// Unified Binary Inspector
// ===========================================================================

pub fn inspect_bytes(source_path: &str, data: &[u8], total_file_size: u64) -> InspectionReport {
    let hex_preview = format_hex_preview(data, 64);
    let mut kv_rows: Vec<(String, String)> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    // 1. QCOW2
    if let Some(q) = parse_qcow2(data) {
        let crypt_str = match q.crypt_method {
            0 => "None",
            1 => "AES (Legacy)",
            2 => "LUKS",
            _ => "Unknown",
        };
        let backing = q
            .backing_file
            .clone()
            .unwrap_or_else(|| String::from("None (Standalone)"));
        if q.cluster_size == 0 {
            warnings.push(format!("Invalid QCOW2 cluster_bits={}", q.cluster_bits));
        }
        kv_rows.push((String::from("Format"), format!("QEMU QCOW2 v{}", q.version)));
        kv_rows.push((
            String::from("Virtual Size"),
            format!(
                "{} ({} MiB)",
                format_bytes_human(q.virtual_size_bytes),
                q.virtual_size_bytes / (1024 * 1024)
            ),
        ));
        kv_rows.push((
            String::from("Cluster Size"),
            format!("{} (2^{} bytes)", format_bytes_human(q.cluster_size), q.cluster_bits),
        ));
        kv_rows.push((String::from("Backing File"), backing));
        kv_rows.push((String::from("Encryption"), String::from(crypt_str)));
        kv_rows.push((
            String::from("L1 Table"),
            format!("{} entries @ 0x{:X}", q.l1_size, q.l1_table_offset),
        ));
        kv_rows.push((
            String::from("Refcount Table"),
            format!("0x{:X} (hdr {} B)", q.refcount_table_offset, q.header_length),
        ));
        kv_rows.push((String::from("Snapshots"), format!("{}", q.nb_snapshots)));
        let headline = format!(
            "QCOW2 v{} | {} virtual | {} clusters",
            q.version,
            format_bytes_human(q.virtual_size_bytes),
            format_bytes_human(q.cluster_size)
        );
        return InspectionReport {
            source_path: String::from(source_path),
            file_size: total_file_size,
            inspected_bytes: data.len(),
            kind: ImageKind::Qcow2,
            parsed: ParsedImage::Qcow2(q),
            headline,
            kv_rows,
            hex_preview,
            warnings,
        };
    }

    // 2. ELF64 / ELF32
    if let Some(e) = parse_elf64(data) {
        let endian = if e.is_little_endian { "Little-Endian (LSB)" } else { "Big-Endian (MSB)" };
        kv_rows.push((
            String::from("ELF Class"),
            format!("ELF{}  •  {}", e.class_bits, endian),
        ));
        kv_rows.push((
            String::from("Machine"),
            format!("{} (0x{:02X})", e.machine_name, e.e_machine),
        ));
        kv_rows.push((String::from("Object Type"), String::from(e.type_name)));
        kv_rows.push((String::from("Entry Point"), format!("0x{:016X}", e.entry_point)));
        kv_rows.push((
            String::from("Program Headers"),
            format!("{} entries ({} B each @ 0x{:X})", e.phnum, e.phentsize, e.phoff),
        ));
        kv_rows.push((
            String::from("Section Headers"),
            format!("{} entries @ 0x{:X}", e.shnum, e.shoff),
        ));
        for (i, ph) in e.phdrs.iter().take(4).enumerate() {
            let r = if ph.flags & 4 != 0 { 'R' } else { '-' };
            let w = if ph.flags & 2 != 0 { 'W' } else { '-' };
            let x = if ph.flags & 1 != 0 { 'X' } else { '-' };
            kv_rows.push((
                format!("PHDR[{i}] {}", ph.type_name),
                format!("vaddr 0x{:X}  memsz {}  [{r}{w}{x}]", ph.vaddr, format_bytes_human(ph.memsz)),
            ));
        }
        let headline = format!(
            "ELF{} {} | entry 0x{:X} | {} phdrs",
            e.class_bits, e.machine_name, e.entry_point, e.phnum
        );
        return InspectionReport {
            source_path: String::from(source_path),
            file_size: total_file_size,
            inspected_bytes: data.len(),
            kind: ImageKind::Elf64,
            parsed: ParsedImage::Elf64(e),
            headline,
            kv_rows,
            hex_preview,
            warnings,
        };
    }

    // 3. FreeModOS `.fmp` (FMPK) Package
    if let Some(f) = parse_fmpk(data) {
        kv_rows.push((
            String::from("Package Format"),
            format!("FMPK v{} ({} file(s), {} B manifest)", f.format_version, f.file_count, f.manifest_len),
        ));
        kv_rows.push((
            String::from("Package ID / Ver"),
            format!("{} v{}", f.pkg_id, f.pkg_version),
        ));
        kv_rows.push((
            String::from("Display Name"),
            if f.pkg_name.is_empty() { String::from("-") } else { f.pkg_name.clone() },
        ));
        kv_rows.push((
            String::from("Kind / ABI"),
            format!("{}  (ABI {})", f.pkg_kind, f.pkg_abi),
        ));
        kv_rows.push((
            String::from("Entry ELF"),
            if f.pkg_entry.is_empty() { String::from("(none)") } else { f.pkg_entry.clone() },
        ));
        kv_rows.push((
            String::from("Capabilities"),
            if f.pkg_caps.is_empty() { String::from("none") } else { f.pkg_caps.clone() },
        ));
        for (idx, ent) in f.files.iter().take(4).enumerate() {
            let codec_s = match ent.codec {
                0 => "raw",
                1 => "deflate64k",
                2 => "lz4-64k",
                _ => "other",
            };
            kv_rows.push((
                format!("File[{idx}]"),
                format!("{} ({}, {})", ent.path, format_bytes_human(ent.raw_size), codec_s),
            ));
        }
        let headline = format!(
            "FMPK v{} | {} v{} | {} files",
            f.format_version, f.pkg_id, f.pkg_version, f.file_count
        );
        return InspectionReport {
            source_path: String::from(source_path),
            file_size: total_file_size,
            inspected_bytes: data.len(),
            kind: ImageKind::FmpkPackage,
            parsed: ParsedImage::Fmpk(f),
            headline,
            kv_rows,
            hex_preview,
            warnings,
        };
    }

    // 4. GPT Partition Table (LBA 1 `EFI PART`)
    if let Some(g) = parse_gpt(data) {
        kv_rows.push((
            String::from("Partition Table"),
            format!(
                "UEFI GPT rev {}.{} ({} B hdr)",
                g.revision >> 16,
                g.revision & 0xFFFF,
                g.header_size
            ),
        ));
        kv_rows.push((String::from("Disk GUID"), g.disk_guid.clone()));
        kv_rows.push((
            String::from("Usable LBAs"),
            format!(
                "{} .. {} (alt LBA {})",
                g.first_usable_lba, g.last_usable_lba, g.alternate_lba
            ),
        ));
        kv_rows.push((
            String::from("Active Partitions"),
            format!("{} populated / {} slots", g.partitions.len(), g.num_part_entries),
        ));
        for part in g.partitions.iter().take(5) {
            let nm = if part.name.is_empty() { part.type_name } else { part.name.as_str() };
            kv_rows.push((
                format!("GPT P{} ({})", part.index, nm),
                format!(
                    "LBA {}..{} ({} MiB) {}",
                    part.first_lba, part.last_lba, part.size_mib, part.type_name
                ),
            ));
        }
        if let Some(pmbr) = &g.protective_mbr {
            kv_rows.push((
                String::from("Protective MBR"),
                format!("0x{:04X} ({} entry)", pmbr.boot_sig, pmbr.partitions.len()),
            ));
        }
        let headline = format!("GPT Disk | {} partition(s) | GUID {}", g.partitions.len(), &g.disk_guid[..8]);
        return InspectionReport {
            source_path: String::from(source_path),
            file_size: total_file_size,
            inspected_bytes: data.len(),
            kind: ImageKind::GptDisk,
            parsed: ParsedImage::Gpt(g),
            headline,
            kv_rows,
            hex_preview,
            warnings,
        };
    }

    // 5. FAT32 Volume Boot Record (VBR / BPB)
    if let Some(fat) = parse_fat32_vbr(data) {
        let cluster_bytes = (fat.bytes_per_sector as u32) * (fat.sectors_per_cluster as u32);
        kv_rows.push((String::from("Filesystem"), format!("{} (BPB VBR)", fat.fs_type)));
        kv_rows.push((
            String::from("OEM Name"),
            if fat.oem_name.is_empty() { String::from("(blank)") } else { fat.oem_name.clone() },
        ));
        kv_rows.push((
            String::from("Volume Label"),
            if fat.volume_label.is_empty() { String::from("NO NAME") } else { fat.volume_label.clone() },
        ));
        kv_rows.push((
            String::from("Geometry"),
            format!(
                "{} B/sec x {} sec/clus = {} B cluster",
                fat.bytes_per_sector, fat.sectors_per_cluster, cluster_bytes
            ),
        ));
        kv_rows.push((
            String::from("Total Capacity"),
            format!("{} MiB ({} sectors)", fat.total_mib, fat.total_sectors),
        ));
        kv_rows.push((
            String::from("FAT Layout"),
            format!(
                "{} FATs x {} sec | resv {} | root clus {}",
                fat.num_fats, fat.fat_size_32, fat.reserved_sectors, fat.root_cluster
            ),
        ));
        kv_rows.push((
            String::from("Volume Serial"),
            format!("{:04X}-{:04X}", fat.volume_serial >> 16, fat.volume_serial & 0xFFFF),
        ));
        kv_rows.push((String::from("Boot Signature"), format!("0x{:04X} (55 AA)", fat.boot_sig)));
        let headline = format!(
            "FAT32 '{}' | {} MiB | {} B/cluster",
            if fat.volume_label.is_empty() { "NO NAME" } else { fat.volume_label.as_str() },
            fat.total_mib,
            cluster_bytes
        );
        return InspectionReport {
            source_path: String::from(source_path),
            file_size: total_file_size,
            inspected_bytes: data.len(),
            kind: ImageKind::Fat32Vbr,
            parsed: ParsedImage::Fat32(fat),
            headline,
            kv_rows,
            hex_preview,
            warnings,
        };
    }

    // 6. MBR Partition Table
    if let Some(m) = parse_mbr(data) {
        kv_rows.push((String::from("Partition Table"), String::from("Legacy MBR (MS-DOS)")));
        kv_rows.push((
            String::from("Disk Signature"),
            format!("0x{:08X} | Boot Sig 0x{:04X}", m.disk_signature, m.boot_sig),
        ));
        kv_rows.push((
            String::from("Partitions"),
            format!("{} active entry/entries", m.partitions.len()),
        ));
        for part in &m.partitions {
            let boot = if part.bootable { "*" } else { " " };
            kv_rows.push((
                format!("MBR P{} [0x{:02X}]{}", part.slot, part.part_type, boot),
                format!(
                    "{} | LBA {} (+{} sec, {} MiB)",
                    part.type_name, part.lba_start, part.sector_count, part.size_mib
                ),
            ));
        }
        let headline = format!("MBR Disk | {} partition(s) | sig 0x{:08X}", m.partitions.len(), m.disk_signature);
        return InspectionReport {
            source_path: String::from(source_path),
            file_size: total_file_size,
            inspected_bytes: data.len(),
            kind: ImageKind::MbrDisk,
            parsed: ParsedImage::Mbr(m),
            headline,
            kv_rows,
            hex_preview,
            warnings,
        };
    }

    // 7. Generic Raw Binary Fallback
    let len = data.len().max(1);
    let zeros = data.iter().filter(|&&b| b == 0).count();
    let printables = data.iter().filter(|&&b| (0x20..=0x7E).contains(&b)).count();
    let zero_pct = ((zeros * 100) / len) as u32;
    let printable_pct = ((printables * 100) / len) as u32;
    let magic_ascii = ascii_trimmed(&data[..data.len().min(16)]);
    kv_rows.push((String::from("Format"), String::from("Unrecognized / Raw Binary")));
    kv_rows.push((String::from("File Size"), format_bytes_human(total_file_size)));
    kv_rows.push((
        String::from("Magic Preview"),
        if magic_ascii.is_empty() { String::from("(non-ASCII)") } else { magic_ascii.clone() },
    ));
    kv_rows.push((
        String::from("Byte Profile"),
        format!("{zero_pct}% zero | {printable_pct}% printable ASCII"),
    ));
    let headline = format!("Raw Binary | {} | {}% ASCII", format_bytes_human(total_file_size), printable_pct);
    InspectionReport {
        source_path: String::from(source_path),
        file_size: total_file_size,
        inspected_bytes: data.len(),
        kind: ImageKind::RawBinary,
        parsed: ParsedImage::Raw(RawInfo {
            magic_ascii,
            zero_pct,
            printable_pct,
        }),
        headline,
        kv_rows,
        hex_preview,
        warnings,
    }
}

// ===========================================================================
// Valid Binary Header Sample Generators (for UI Sample Inspect & Unit Tests)
// ===========================================================================

pub fn make_sample_binary(kind: SampleKind) -> Vec<u8> {
    match kind {
        SampleKind::Qcow2 => make_sample_qcow2(),
        SampleKind::Fat32 => make_sample_fat32(),
        SampleKind::GptMbr => make_sample_gpt_mbr(),
        SampleKind::Elf64 => make_sample_elf64(),
        SampleKind::Fmpk => make_sample_fmpk(),
    }
}

pub fn make_sample_qcow2() -> Vec<u8> {
    let backing = b"base/freemodos-slim-v05.qcow2";
    let backing_off: u64 = 128;
    let mut buf = vec![0u8; 256];
    buf[0..4].copy_from_slice(b"QFI\xfb");
    buf[4..8].copy_from_slice(&3u32.to_be_bytes()); // v3
    buf[8..16].copy_from_slice(&backing_off.to_be_bytes());
    buf[16..20].copy_from_slice(&(backing.len() as u32).to_be_bytes());
    buf[20..24].copy_from_slice(&16u32.to_be_bytes()); // 64 KiB cluster
    let virt_size: u64 = 512 * 1024 * 1024; // 512 MiB
    buf[24..32].copy_from_slice(&virt_size.to_be_bytes());
    buf[32..36].copy_from_slice(&0u32.to_be_bytes()); // no crypt
    buf[36..40].copy_from_slice(&64u32.to_be_bytes()); // l1_size
    buf[40..48].copy_from_slice(&0x0003_0000u64.to_be_bytes()); // l1_table_offset
    buf[48..56].copy_from_slice(&0x0001_0000u64.to_be_bytes()); // refcount_table_offset
    buf[56..60].copy_from_slice(&1u32.to_be_bytes()); // refcount_table_clusters
    buf[60..64].copy_from_slice(&2u32.to_be_bytes()); // 2 snapshots
    buf[96..100].copy_from_slice(&4u32.to_be_bytes()); // refcount_order (16-bit)
    buf[100..104].copy_from_slice(&104u32.to_be_bytes()); // header_length
    buf[backing_off as usize..backing_off as usize + backing.len()].copy_from_slice(backing);
    buf
}

pub fn make_sample_fat32() -> Vec<u8> {
    let mut buf = vec![0u8; 512];
    buf[0..3].copy_from_slice(&[0xEB, 0x58, 0x90]); // jump + NOP
    buf[3..11].copy_from_slice(b"FREEMOD5"); // OEM name
    buf[11..13].copy_from_slice(&512u16.to_le_bytes()); // bytes/sector
    buf[13] = 8; // 8 sectors/cluster = 4 KiB
    buf[14..16].copy_from_slice(&32u16.to_le_bytes()); // reserved sectors
    buf[16] = 2; // 2 FATs
    buf[17..19].copy_from_slice(&0u16.to_le_bytes()); // root_entries = 0 (FAT32)
    buf[21] = 0xF8; // fixed disk
    let total_sectors: u32 = 160 * 2048; // 160 MiB
    buf[32..36].copy_from_slice(&total_sectors.to_le_bytes());
    buf[36..40].copy_from_slice(&320u32.to_le_bytes()); // fat_size_32
    buf[44..48].copy_from_slice(&2u32.to_le_bytes()); // root_cluster
    buf[66] = 0x29; // extended boot sig
    buf[67..71].copy_from_slice(&0xF005_BA11u32.to_le_bytes()); // serial
    buf[71..82].copy_from_slice(b"FREEMODOS  ");
    buf[82..90].copy_from_slice(b"FAT32   ");
    buf[510] = 0x55;
    buf[511] = 0xAA;
    buf
}

pub fn make_sample_gpt_mbr() -> Vec<u8> {
    let mut buf = vec![0u8; 2048]; // LBA 0 (MBR) + LBA 1 (GPT hdr) + LBA 2..3 (GPT entries)
    // Protective MBR at LBA 0
    buf[440..444].copy_from_slice(&0x2026_0500u32.to_le_bytes());
    buf[446] = 0x00; // non-bootable protective entry
    buf[446 + 4] = 0xEE; // GPT Protective
    buf[446 + 8..446 + 12].copy_from_slice(&1u32.to_le_bytes());
    buf[446 + 12..446 + 16].copy_from_slice(&327679u32.to_le_bytes());
    buf[510] = 0x55;
    buf[511] = 0xAA;

    // GPT Header at LBA 1 (offset 512)
    let g = &mut buf[512..1024];
    g[0..8].copy_from_slice(b"EFI PART");
    g[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes()); // rev 1.0
    g[12..16].copy_from_slice(&92u32.to_le_bytes());
    g[24..32].copy_from_slice(&1u64.to_le_bytes()); // my_lba
    g[32..40].copy_from_slice(&327679u64.to_le_bytes()); // alternate_lba
    g[40..48].copy_from_slice(&34u64.to_le_bytes()); // first_usable_lba
    g[48..56].copy_from_slice(&327646u64.to_le_bytes()); // last_usable_lba
    // Disk GUID: 46524545-4D4F-444F-5330-350000000001
    g[56..72].copy_from_slice(&[
        0x45, 0x45, 0x52, 0x46, 0x4F, 0x4D, 0x4F, 0x44, 0x53, 0x30, 0x35, 0x00, 0x00, 0x00,
        0x00, 0x01,
    ]);
    g[72..80].copy_from_slice(&2u64.to_le_bytes()); // part_entry_lba = 2 (offset 1024)
    g[80..84].copy_from_slice(&128u32.to_le_bytes()); // num_part_entries
    g[84..88].copy_from_slice(&128u32.to_le_bytes()); // part_entry_size

    // GPT Entry 1 at offset 1024: EFI System Partition (C12A7328-F81F-11D2-BA4B-00A0C93EC93B)
    let e1 = &mut buf[1024..1152];
    e1[0..16].copy_from_slice(&[
        0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E,
        0xC9, 0x3B,
    ]);
    e1[32..40].copy_from_slice(&2048u64.to_le_bytes()); // first_lba
    e1[40..48].copy_from_slice(&67583u64.to_le_bytes()); // 32 MiB
    for (i, ch) in "FREEMODOS-ESP".encode_utf16().enumerate() {
        e1[56 + i * 2..56 + i * 2 + 2].copy_from_slice(&ch.to_le_bytes());
    }

    // GPT Entry 2 at offset 1152: Basic Data (EBD0A0A2-B9E5-4433-87C0-68B6B72699C7)
    let e2 = &mut buf[1152..1280];
    e2[0..16].copy_from_slice(&[
        0xA2, 0xA0, 0xD0, 0xEB, 0xE5, 0xB9, 0x33, 0x44, 0x87, 0xC0, 0x68, 0xB6, 0xB7, 0x26,
        0x99, 0xC7,
    ]);
    e2[32..40].copy_from_slice(&67584u64.to_le_bytes());
    e2[40..48].copy_from_slice(&327646u64.to_le_bytes()); // ~127 MiB
    for (i, ch) in "FREEMODOS-HOME".encode_utf16().enumerate() {
        e2[56 + i * 2..56 + i * 2 + 2].copy_from_slice(&ch.to_le_bytes());
    }

    buf
}

pub fn make_sample_elf64() -> Vec<u8> {
    let mut buf = vec![0u8; 256];
    buf[0..4].copy_from_slice(b"\x7fELF");
    buf[4] = 2; // ELF64
    buf[5] = 1; // Little Endian
    buf[6] = 1; // EV_CURRENT
    buf[7] = 0; // SysV
    buf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    buf[18..20].copy_from_slice(&0x3Eu16.to_le_bytes()); // EM_X86_64
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    buf[24..32].copy_from_slice(&0x0000_0000_0040_1000u64.to_le_bytes()); // entry
    buf[32..40].copy_from_slice(&64u64.to_le_bytes()); // phoff = 64
    buf[40..48].copy_from_slice(&0u64.to_le_bytes()); // shoff
    buf[52..54].copy_from_slice(&64u16.to_le_bytes()); // ehsize
    buf[54..56].copy_from_slice(&56u16.to_le_bytes()); // phentsize
    buf[56..58].copy_from_slice(&2u16.to_le_bytes()); // phnum = 2
    buf[60..62].copy_from_slice(&12u16.to_le_bytes()); // shnum = 12

    // PHDR 0: PT_LOAD R-X (.text)
    let p0 = &mut buf[64..120];
    p0[0..4].copy_from_slice(&1u32.to_le_bytes()); // PT_LOAD
    p0[4..8].copy_from_slice(&5u32.to_le_bytes()); // PF_R | PF_X
    p0[16..24].copy_from_slice(&0x0000_0000_0040_1000u64.to_le_bytes());
    p0[32..40].copy_from_slice(&(180 * 1024u64).to_le_bytes());
    p0[40..48].copy_from_slice(&(180 * 1024u64).to_le_bytes());

    // PHDR 1: PT_LOAD RW- (.data/.bss)
    let p1 = &mut buf[120..176];
    p1[0..4].copy_from_slice(&1u32.to_le_bytes()); // PT_LOAD
    p1[4..8].copy_from_slice(&6u32.to_le_bytes()); // PF_R | PF_W
    p1[16..24].copy_from_slice(&0x0000_0000_0043_0000u64.to_le_bytes());
    p1[32..40].copy_from_slice(&(24 * 1024u64).to_le_bytes());
    p1[40..48].copy_from_slice(&(64 * 1024u64).to_le_bytes());
    buf
}

pub fn make_sample_fmpk() -> Vec<u8> {
    let manifest = "id boxstudio\nversion 0.1.0\nname BoxStudio Pro\nsummary Guided VM profile manager and binary image inspector\nkind app\nabi 1\nentry bin/boxstudio.elf\ncaps home-files\n";
    let mbytes = manifest.as_bytes();
    let mut out = Vec::new();
    out.extend_from_slice(b"FMPK");
    out.extend_from_slice(&1u16.to_le_bytes()); // format v1
    out.extend_from_slice(&1u16.to_le_bytes()); // file_count = 1
    out.extend_from_slice(&(mbytes.len() as u32).to_le_bytes());
    out.extend_from_slice(mbytes);
    // File entry 0: bin/boxstudio.elf
    let fpath = b"bin/boxstudio.elf";
    out.extend_from_slice(&(fpath.len() as u16).to_le_bytes());
    out.extend_from_slice(fpath);
    out.extend_from_slice(&(294_912u64).to_le_bytes()); // raw size
    out.extend_from_slice(&[0xABu8; 32]); // sha256 placeholder
    out
}
