//! Built-in binary presets (ELF64, PE32+, PNG, Float/UTF-8 test vector) and live
//! binary header/structure analyzers for HexView.

use alloc::{format, string::String, vec, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionTone {
    Magic,
    Header,
    Address,
    Code,
    Data,
    StringLit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructRegion {
    pub name: String,
    pub offset: usize,
    pub len: usize,
    pub value: String,
    pub tone: RegionTone,
}

#[derive(Clone, Debug)]
pub struct FormatAnalysis {
    pub badge: String,
    pub summary: String,
    pub regions: Vec<StructRegion>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetKind {
    Elf64,
    Pe64,
    Png,
    Vectors,
}

impl PresetKind {
    pub const ALL: [Self; 4] = [Self::Elf64, Self::Pe64, Self::Png, Self::Vectors];

    pub fn filename(self) -> &'static str {
        match self {
            Self::Elf64 => "elf64_demo.elf",
            Self::Pe64 => "pe64_demo.exe",
            Self::Png => "sample_icon.png",
            Self::Vectors => "floats_utf8.bin",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Elf64 => "ELF64",
            Self::Pe64 => "PE32+",
            Self::Png => "PNG",
            Self::Vectors => "DATA",
        }
    }

    pub fn bytes(self) -> Vec<u8> {
        match self {
            Self::Elf64 => build_sample_elf64(),
            Self::Pe64 => build_sample_pe64(),
            Self::Png => build_sample_png(),
            Self::Vectors => build_sample_vectors(),
        }
    }
}

fn put_u16_le(buf: &mut [u8], off: usize, v: u16) {
    if off + 2 <= buf.len() {
        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }
}

fn put_u32_le(buf: &mut [u8], off: usize, v: u32) {
    if off + 4 <= buf.len() {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
}

fn put_u64_le(buf: &mut [u8], off: usize, v: u64) {
    if off + 8 <= buf.len() {
        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }
}

fn put_u32_be(buf: &mut [u8], off: usize, v: u32) {
    if off + 4 <= buf.len() {
        buf[off..off + 4].copy_from_slice(&v.to_be_bytes());
    }
}

fn put_bytes(buf: &mut [u8], off: usize, src: &[u8]) {
    if off < buf.len() {
        let take = src.len().min(buf.len() - off);
        buf[off..off + take].copy_from_slice(&src[..take]);
    }
}

/// Generates a rich, spec-accurate 384-byte x86_64 ELF64 binary with header,
/// 2 program headers, `.text` machine code, `.rodata` strings & IEEE-754 constants,
/// and `.shstrtab`.
pub fn build_sample_elf64() -> Vec<u8> {
    let mut b = vec![0u8; 384];
    // ELF64 header (0x00..0x40)
    put_bytes(&mut b, 0x00, b"\x7FELF");
    b[0x04] = 2; // ELFCLASS64
    b[0x05] = 1; // ELFDATA2LSB
    b[0x06] = 1; // EV_CURRENT
    b[0x07] = 0; // ELFOSABI_SYSV
    put_u16_le(&mut b, 0x10, 2); // ET_EXEC
    put_u16_le(&mut b, 0x12, 0x3E); // EM_X86_64
    put_u32_le(&mut b, 0x14, 1); // EV_CURRENT
    put_u64_le(&mut b, 0x18, 0x0000_0000_0040_00C0); // e_entry
    put_u64_le(&mut b, 0x20, 0x40); // e_phoff
    put_u64_le(&mut b, 0x28, 0x0140); // e_shoff
    put_u32_le(&mut b, 0x30, 0); // e_flags
    put_u16_le(&mut b, 0x34, 64); // e_ehsize
    put_u16_le(&mut b, 0x36, 56); // e_phentsize
    put_u16_le(&mut b, 0x38, 2); // e_phnum
    put_u16_le(&mut b, 0x3A, 64); // e_shentsize
    put_u16_le(&mut b, 0x3C, 1); // e_shnum
    put_u16_le(&mut b, 0x3E, 0); // e_shstrndx

    // Program Header 0: PT_LOAD RX (.text @ 0x40..0x78)
    put_u32_le(&mut b, 0x40, 1); // PT_LOAD
    put_u32_le(&mut b, 0x44, 5); // PF_R | PF_X
    put_u64_le(&mut b, 0x48, 0xC0); // p_offset
    put_u64_le(&mut b, 0x50, 0x0040_00C0); // p_vaddr
    put_u64_le(&mut b, 0x58, 0x0040_00C0); // p_paddr
    put_u64_le(&mut b, 0x60, 0x40); // p_filesz
    put_u64_le(&mut b, 0x68, 0x40); // p_memsz
    put_u64_le(&mut b, 0x70, 0x1000); // p_align

    // Program Header 1: PT_LOAD RO (.rodata @ 0x78..0xB0)
    put_u32_le(&mut b, 0x78, 1); // PT_LOAD
    put_u32_le(&mut b, 0x7C, 4); // PF_R
    put_u64_le(&mut b, 0x80, 0x0100); // p_offset
    put_u64_le(&mut b, 0x88, 0x0040_1000); // p_vaddr
    put_u64_le(&mut b, 0x90, 0x0040_1000); // p_paddr
    put_u64_le(&mut b, 0x98, 0x40); // p_filesz
    put_u64_le(&mut b, 0xA0, 0x40); // p_memsz
    put_u64_le(&mut b, 0xA8, 0x1000); // p_align

    // Marker comment padding (0xB0..0xC0)
    put_bytes(&mut b, 0xB0, b"FMOS-ABI-v1.0\0\x90\x90");

    // .text x86_64 instructions (0xC0..0x100)
    let code: [u8; 40] = [
        0x55, // push rbp
        0x48, 0x89, 0xE5, // mov rbp, rsp
        0x48, 0xC7, 0xC0, 0x01, 0x00, 0x00, 0x00, // mov rax, 1 (SYS_WRITE)
        0x48, 0xC7, 0xC7, 0x01, 0x00, 0x00, 0x00, // mov rdi, 1
        0x48, 0x8D, 0x35, 0x29, 0x00, 0x00, 0x00, // lea rsi, [rip+0x29]
        0x48, 0xC7, 0xC2, 0x1A, 0x00, 0x00, 0x00, // mov rdx, 26
        0x0F, 0x05, // syscall
        0x31, 0xC0, // xor eax, eax
        0x5D, // pop rbp
        0xC3, // ret
        0x90, 0x90, // nop; nop
    ];
    put_bytes(&mut b, 0xC0, &code);
    // Embedded IEEE-754 constants right after code for fun inspection:
    // pi f32 (0x40490FDB), -42.5 f32 (0xC22A0000), 2026 u32, 0xDEADBEEF
    put_u32_le(&mut b, 0xE8, 0x4049_0FDB); // 3.1415927f32
    put_u32_le(&mut b, 0xEC, 0xC22A_0000); // -42.5f32
    put_u32_le(&mut b, 0xF0, 0xDEAD_BEEF);
    put_u32_le(&mut b, 0xF4, 0xCAFE_BABE);
    put_u64_le(&mut b, 0xF8, 0x4009_21FB_5444_2D18); // pi f64

    // .rodata strings (0x100..0x140)
    put_bytes(&mut b, 0x100, b"FreeModOS HexView ELF64!\n\0");
    put_bytes(&mut b, 0x11C, b"Inspect LE/BE + UTF-8: ");
    put_bytes(&mut b, 0x133, b"OK\0\xFF\xFE\x00");

    // Section table / string trailer (0x140..0x180)
    put_bytes(&mut b, 0x140, b"\0.text\0.rodata\0.shstrtab\0.note.fmos\0");
    put_bytes(&mut b, 0x164, b"BUILD=2026-x86_64\0");
    b[0x17E] = 0xAA;
    b[0x17F] = 0x55;
    b
}

/// Generates a realistic 384-byte Windows PE32+ (AMD64) binary with DOS header,
/// DOS stub message, `PE\0\0`, COFF header, Optional Header PE32+, and 2 section headers.
pub fn build_sample_pe64() -> Vec<u8> {
    let mut b = vec![0u8; 384];
    // DOS Header (0x00..0x40)
    put_bytes(&mut b, 0x00, b"MZ");
    put_u16_le(&mut b, 0x02, 0x0090); // e_cblp
    put_u16_le(&mut b, 0x04, 0x0003); // e_cp
    put_u16_le(&mut b, 0x08, 0x0004); // e_cparhdr
    put_u16_le(&mut b, 0x0C, 0xFFFF); // e_maxalloc
    put_u16_le(&mut b, 0x10, 0x00B8); // e_sp
    put_u16_le(&mut b, 0x18, 0x0040); // e_lfarlc
    put_u32_le(&mut b, 0x3C, 0x0000_0080); // e_lfanew -> 0x80

    // DOS stub (0x40..0x80)
    put_bytes(&mut b, 0x40, b"\x0E\x1F\xBA\x0E\x00\xB4\x09\xCD\x21\xB8\x01\x4C\xCD\x21");
    put_bytes(&mut b, 0x4E, b"This program runs on FreeModOS PE Loader.\r\n$\0");

    // PE Signature + COFF File Header (0x80..0x98)
    put_bytes(&mut b, 0x80, b"PE\0\0");
    put_u16_le(&mut b, 0x84, 0x8664); // IMAGE_FILE_MACHINE_AMD64
    put_u16_le(&mut b, 0x86, 2); // NumberOfSections
    put_u32_le(&mut b, 0x88, 0x694C_1200); // TimeDateStamp
    put_u16_le(&mut b, 0x94, 0x0070); // SizeOfOptionalHeader (compact)
    put_u16_le(&mut b, 0x96, 0x0022); // EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE

    // Optional Header PE32+ (0x98..0x108)
    put_u16_le(&mut b, 0x98, 0x020B); // PE32+ magic
    b[0x9A] = 14; // MajorLinkerVersion
    b[0x9B] = 40; // MinorLinkerVersion
    put_u32_le(&mut b, 0x9C, 0x0200); // SizeOfCode
    put_u32_le(&mut b, 0xA8, 0x1000); // AddressOfEntryPoint
    put_u32_le(&mut b, 0xAC, 0x1000); // BaseOfCode
    put_u64_le(&mut b, 0xB0, 0x0000_0001_4000_0000); // ImageBase
    put_u32_le(&mut b, 0xB8, 0x1000); // SectionAlignment
    put_u32_le(&mut b, 0xBC, 0x0200); // FileAlignment
    put_u16_le(&mut b, 0xC0, 10); // MajorOSVersion
    put_u32_le(&mut b, 0xD0, 0x4000); // SizeOfImage
    put_u32_le(&mut b, 0xD4, 0x0200); // SizeOfHeaders
    put_u16_le(&mut b, 0xDC, 2); // IMAGE_SUBSYSTEM_WINDOWS_GUI
    put_u16_le(&mut b, 0xDE, 0x8160); // DllCharacteristics (ASLR|NX|HIGH_ENTROPY)

    // Section Header 0: .text (0x108..0x130)
    put_bytes(&mut b, 0x108, b".text\0\0\0");
    put_u32_le(&mut b, 0x110, 0x0180); // VirtualSize
    put_u32_le(&mut b, 0x114, 0x1000); // VirtualAddress
    put_u32_le(&mut b, 0x118, 0x0200); // SizeOfRawData
    put_u32_le(&mut b, 0x11C, 0x0160); // PointerToRawData
    put_u32_le(&mut b, 0x12C, 0x6000_0020); // CNT_CODE | MEM_EXECUTE | MEM_READ

    // Section Header 1: .rdata (0x130..0x158)
    put_bytes(&mut b, 0x130, b".rdata\0\0");
    put_u32_le(&mut b, 0x138, 0x0080);
    put_u32_le(&mut b, 0x13C, 0x2000);
    put_u32_le(&mut b, 0x140, 0x0200);
    put_u32_le(&mut b, 0x144, 0x0160);
    put_u32_le(&mut b, 0x154, 0x4000_0040); // CNT_INITIALIZED_DATA | MEM_READ

    // Payload stub (0x158..0x180)
    put_bytes(&mut b, 0x158, b"KERNEL32.dll\0USER32.dll\0ExitProcess\0");
    b
}

/// Generates a valid PNG binary container with Signature, IHDR, tEXt, IDAT, and IEND chunks.
pub fn build_sample_png() -> Vec<u8> {
    let mut out = Vec::with_capacity(320);
    // 8-byte PNG signature
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);

    let push_chunk = |dst: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]| {
        dst.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        dst.extend_from_slice(tag);
        dst.extend_from_slice(payload);
        let mut crc_in = Vec::with_capacity(4 + payload.len());
        crc_in.extend_from_slice(tag);
        crc_in.extend_from_slice(payload);
        let crc = crc32_ieee(&crc_in);
        dst.extend_from_slice(&crc.to_be_bytes());
    };

    // IHDR: 640x480, 8-bit RGBA (color_type=6)
    let mut ihdr = [0u8; 13];
    put_u32_be(&mut ihdr, 0, 640);
    put_u32_be(&mut ihdr, 4, 480);
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    ihdr[10] = 0; // deflate
    ihdr[11] = 0; // adaptive filter
    ihdr[12] = 0; // no interlace
    push_chunk(&mut out, b"IHDR", &ihdr);

    // tEXt metadata chunk
    push_chunk(&mut out, b"tEXt", b"Software\0FreeModOS HexView 0.1.0");
    push_chunk(&mut out, b"tEXt", b"Comment\0Inspect big-endian chunks & CRC32!");

    // Simulated compressed IDAT payload
    let idat: [u8; 48] = [
        0x78, 0x9C, 0xED, 0xC1, 0x01, 0x0D, 0x00, 0x00, 0x00, 0xC2, 0xA0, 0xF7, 0x4F, 0x6D,
        0x0E, 0x37, 0xA0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x18, 0x38, 0xBD, 0xF8, 0xFF, 0x1E, 0x29, 0x3B, 0xFF, 0x34, 0xD3, 0x99, 0xFF, 0xFB,
        0xBF, 0x24, 0x00, 0x7A, 0x02, 0x01,
    ];
    push_chunk(&mut out, b"IDAT", &idat);

    // IEND
    push_chunk(&mut out, b"IEND", &[]);
    out
}

/// Generates a 256-byte endianness, IEEE-754 float, and UTF-8 decoder test buffer.
pub fn build_sample_vectors() -> Vec<u8> {
    let mut b = vec![0u8; 256];
    // 0x00: Magic + LE/BE integers
    put_bytes(&mut b, 0x00, b"HXVW");
    put_u16_le(&mut b, 0x04, 0x1234);
    put_u16_le(&mut b, 0x06, (-1234i16) as u16);
    put_u32_le(&mut b, 0x08, 0xDEAD_BEEF);
    put_u32_be(&mut b, 0x0C, 0x0102_0304);

    // 0x10: IEEE-754 f32 constants (LE)
    put_u32_le(&mut b, 0x10, 0x4049_0FDB); // 3.1415927
    put_u32_le(&mut b, 0x14, 0xBF80_0000); // -1.0
    put_u32_le(&mut b, 0x18, 0x42C8_0000); // 100.0
    put_u32_le(&mut b, 0x1C, 0x7F80_0000); // +Inf

    // 0x20: IEEE-754 f64 constants (LE)
    put_u64_le(&mut b, 0x20, 0x4009_21FB_5444_2D18); // pi f64
    put_u64_le(&mut b, 0x28, 0x4005_BF0A_8B14_5769); // e f64

    // 0x30: UTF-8 & ASCII showcase
    put_bytes(&mut b, 0x30, "FreeModOS UTF-8: 한글 & ASCII!".as_bytes());
    put_bytes(&mut b, 0x60, b"0123456789ABCDEF fedcba9876543210");

    // 0x80..0xFF: full 0x00..0x7F byte ramp for visual palette inspection
    for i in 0..128usize {
        b[0x80 + i] = (i * 2) as u8;
    }
    b
}

/// Standard IEEE 802.3 CRC-32 (polynomial `0xEDB88320`).
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn read_u16_le(data: &[u8], off: usize) -> Option<u16> {
    let s = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u16_be(data: &[u8], off: usize) -> Option<u16> {
    let s = data.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let s = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u32_be(data: &[u8], off: usize) -> Option<u32> {
    let s = data.get(off..off + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64_le(data: &[u8], off: usize) -> Option<u64> {
    let s = data.get(off..off + 8)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

fn read_u64_be(data: &[u8], off: usize) -> Option<u64> {
    let s = data.get(off..off + 8)?;
    Some(u64::from_be_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

/// Automatically detects ELF, PE, PNG, or raw binary formats and returns annotated structure regions.
pub fn analyze_buffer(data: &[u8]) -> FormatAnalysis {
    if data.len() >= 16 && &data[0..4] == b"\x7FELF" {
        return analyze_elf(data);
    }
    if data.len() >= 64 && &data[0..2] == b"MZ" {
        if let Some(pe) = analyze_pe(data) {
            return pe;
        }
    }
    if data.len() >= 24 && &data[0..8] == b"\x89PNG\r\n\x1A\n" {
        return analyze_png(data);
    }
    analyze_generic(data)
}

fn analyze_elf(data: &[u8]) -> FormatAnalysis {
    let is_64 = data[4] == 2;
    let is_le = data[5] != 2;
    let class_str = if is_64 { "ELF64" } else { "ELF32" };
    let end_str = if is_le { "LE" } else { "BE" };
    let r16 = |o| if is_le { read_u16_le(data, o) } else { read_u16_be(data, o) };
    let r32 = |o| if is_le { read_u32_le(data, o) } else { read_u32_be(data, o) };
    let r64 = |o| if is_le { read_u64_le(data, o) } else { read_u64_be(data, o) };

    let mut regions = Vec::new();
    regions.push(StructRegion {
        name: String::from("e_ident.magic"),
        offset: 0,
        len: 4,
        value: String::from("\\x7FELF"),
        tone: RegionTone::Magic,
    });
    regions.push(StructRegion {
        name: String::from("e_ident.class/end"),
        offset: 4,
        len: 4,
        value: format!("{class_str} {end_str} v{}", data[6]),
        tone: RegionTone::Header,
    });

    let mut arch = "Unknown";
    let mut kind = "OBJ";
    if let Some(et) = r16(0x10) {
        kind = match et {
            1 => "REL",
            2 => "EXEC",
            3 => "DYN",
            4 => "CORE",
            _ => "OTHER",
        };
        regions.push(StructRegion {
            name: String::from("e_type"),
            offset: 0x10,
            len: 2,
            value: format!("ET_{kind} ({et})"),
            tone: RegionTone::Header,
        });
    }
    if let Some(em) = r16(0x12) {
        arch = match em {
            0x03 => "x86",
            0x28 => "ARM",
            0x3E => "x86_64",
            0xB7 => "AArch64",
            0xF3 => "RISC-V",
            _ => "Arch",
        };
        regions.push(StructRegion {
            name: String::from("e_machine"),
            offset: 0x12,
            len: 2,
            value: format!("{arch} (0x{em:02X})"),
            tone: RegionTone::Header,
        });
    }

    if is_64 && data.len() >= 64 {
        if let Some(entry) = r64(0x18) {
            regions.push(StructRegion {
                name: String::from("e_entry"),
                offset: 0x18,
                len: 8,
                value: format!("0x{entry:08X}"),
                tone: RegionTone::Address,
            });
        }
        let phoff = r64(0x20).unwrap_or(0) as usize;
        let shoff = r64(0x28).unwrap_or(0) as usize;
        let phentsize = r16(0x36).unwrap_or(56) as usize;
        let phnum = r16(0x38).unwrap_or(0) as usize;
        regions.push(StructRegion {
            name: String::from("e_phoff"),
            offset: 0x20,
            len: 8,
            value: format!("0x{phoff:X} ({phnum} hdrs)"),
            tone: RegionTone::Address,
        });
        if shoff > 0 {
            regions.push(StructRegion {
                name: String::from("e_shoff"),
                offset: 0x28,
                len: 8,
                value: format!("0x{shoff:X}"),
                tone: RegionTone::Address,
            });
        }

        // Parse up to 8 program headers safely.
        if phentsize >= 56 && phoff > 0 {
            for i in 0..phnum.min(8) {
                let base = phoff.saturating_add(i.saturating_mul(phentsize));
                if base + 56 > data.len() {
                    break;
                }
                let p_type = r32(base).unwrap_or(0);
                let p_flags = r32(base + 4).unwrap_or(0);
                let p_off = r64(base + 8).unwrap_or(0) as usize;
                let p_vaddr = r64(base + 16).unwrap_or(0);
                let p_filesz = r64(base + 32).unwrap_or(0) as usize;
                let pt_name = match p_type {
                    1 => "PT_LOAD",
                    2 => "PT_DYNAMIC",
                    3 => "PT_INTERP",
                    4 => "PT_NOTE",
                    6 => "PT_PHDR",
                    _ => "PT_OTHER",
                };
                let r_ch = if p_flags & 4 != 0 { 'R' } else { '-' };
                let w_ch = if p_flags & 2 != 0 { 'W' } else { '-' };
                let x_ch = if p_flags & 1 != 0 { 'X' } else { '-' };
                regions.push(StructRegion {
                    name: format!("phdr[{i}] {pt_name}"),
                    offset: base,
                    len: 56,
                    value: format!("{r_ch}{w_ch}{x_ch} @ 0x{p_vaddr:X}"),
                    tone: RegionTone::Header,
                });
                if p_type == 1 && p_filesz > 0 && p_off < data.len() {
                    let clamped = p_filesz.min(data.len() - p_off);
                    let seg_label = if p_flags & 1 != 0 {
                        format!("seg[{i}] .text")
                    } else {
                        format!("seg[{i}] .rodata")
                    };
                    regions.push(StructRegion {
                        name: seg_label,
                        offset: p_off,
                        len: clamped,
                        value: format!("{clamped} B ({r_ch}{w_ch}{x_ch})"),
                        tone: if p_flags & 1 != 0 {
                            RegionTone::Code
                        } else {
                            RegionTone::Data
                        },
                    });
                }
            }
        }
    } else if !is_64 && data.len() >= 52 {
        if let Some(entry) = r32(0x18) {
            regions.push(StructRegion {
                name: String::from("e_entry"),
                offset: 0x18,
                len: 4,
                value: format!("0x{entry:08X}"),
                tone: RegionTone::Address,
            });
        }
    }

    append_printable_strings(data, &mut regions, 6);

    FormatAnalysis {
        badge: format!("{class_str} {arch} {kind}"),
        summary: format!("{class_str} ({end_str}) {arch} {kind}, {} B", data.len()),
        regions,
    }
}

fn analyze_pe(data: &[u8]) -> Option<FormatAnalysis> {
    let e_lfanew = read_u32_le(data, 0x3C)? as usize;
    if e_lfanew + 24 > data.len() || &data[e_lfanew..e_lfanew + 4] != b"PE\0\0" {
        return None;
    }
    let machine = read_u16_le(data, e_lfanew + 4)?;
    let num_sec = read_u16_le(data, e_lfanew + 6)? as usize;
    let opt_size = read_u16_le(data, e_lfanew + 20)? as usize;
    let arch = match machine {
        0x014C => "x86",
        0x8664 => "AMD64",
        0xAA64 => "ARM64",
        _ => "PE",
    };

    let mut regions = Vec::new();
    regions.push(StructRegion {
        name: String::from("DOS.e_magic"),
        offset: 0,
        len: 2,
        value: String::from("MZ"),
        tone: RegionTone::Magic,
    });
    regions.push(StructRegion {
        name: String::from("DOS.e_lfanew"),
        offset: 0x3C,
        len: 4,
        value: format!("0x{e_lfanew:04X}"),
        tone: RegionTone::Address,
    });
    regions.push(StructRegion {
        name: String::from("PE.Signature"),
        offset: e_lfanew,
        len: 4,
        value: String::from("PE\\0\\0"),
        tone: RegionTone::Magic,
    });
    regions.push(StructRegion {
        name: String::from("COFF.Machine"),
        offset: e_lfanew + 4,
        len: 2,
        value: format!("{arch} (0x{machine:04X})"),
        tone: RegionTone::Header,
    });
    regions.push(StructRegion {
        name: String::from("COFF.Sections"),
        offset: e_lfanew + 6,
        len: 2,
        value: format!("{num_sec} sections"),
        tone: RegionTone::Header,
    });

    let opt_off = e_lfanew + 24;
    let mut pe_kind = "PE32";
    if opt_size >= 24 && opt_off + 24 <= data.len() {
        let opt_magic = read_u16_le(data, opt_off).unwrap_or(0);
        pe_kind = match opt_magic {
            0x020B => "PE32+",
            0x010B => "PE32",
            _ => "PE",
        };
        regions.push(StructRegion {
            name: String::from("Opt.Magic"),
            offset: opt_off,
            len: 2,
            value: format!("{pe_kind} (0x{opt_magic:04X})"),
            tone: RegionTone::Header,
        });
        if let Some(ep) = read_u32_le(data, opt_off + 16) {
            regions.push(StructRegion {
                name: String::from("Opt.EntryRVA"),
                offset: opt_off + 16,
                len: 4,
                value: format!("0x{ep:08X}"),
                tone: RegionTone::Address,
            });
        }
        if opt_magic == 0x020B && opt_off + 32 <= data.len() {
            if let Some(base) = read_u64_le(data, opt_off + 24) {
                regions.push(StructRegion {
                    name: String::from("Opt.ImageBase"),
                    offset: opt_off + 24,
                    len: 8,
                    value: format!("0x{base:X}"),
                    tone: RegionTone::Address,
                });
            }
        }
    }

    let sec_off = opt_off.saturating_add(opt_size);
    for i in 0..num_sec.min(8) {
        let base = sec_off.saturating_add(i * 40);
        if base + 40 > data.len() {
            break;
        }
        let raw_name = &data[base..base + 8];
        let end = raw_name.iter().position(|&c| c == 0).unwrap_or(8);
        let name = core::str::from_utf8(&raw_name[..end]).unwrap_or("sec");
        let rva = read_u32_le(data, base + 12).unwrap_or(0);
        let raw_sz = read_u32_le(data, base + 16).unwrap_or(0);
        regions.push(StructRegion {
            name: format!("sec[{i}] {name}"),
            offset: base,
            len: 40,
            value: format!("RVA 0x{rva:X}, {raw_sz}B"),
            tone: if name == ".text" {
                RegionTone::Code
            } else {
                RegionTone::Data
            },
        });
    }

    append_printable_strings(data, &mut regions, 4);

    Some(FormatAnalysis {
        badge: format!("{pe_kind} {arch}"),
        summary: format!("{pe_kind} {arch} ({num_sec} sections), {} B", data.len()),
        regions,
    })
}

fn analyze_png(data: &[u8]) -> FormatAnalysis {
    let mut regions = Vec::new();
    regions.push(StructRegion {
        name: String::from("PNG.Signature"),
        offset: 0,
        len: 8,
        value: String::from("89 50 4E 47 ..."),
        tone: RegionTone::Magic,
    });

    let mut dims = String::from("PNG Image");
    let mut pos = 8usize;
    let mut count = 0usize;
    while pos + 12 <= data.len() && count < 20 {
        let clen = read_u32_be(data, pos).unwrap_or(0) as usize;
        let tag_bytes = &data[pos + 4..pos + 8];
        let tag = core::str::from_utf8(tag_bytes).unwrap_or("????");
        let total = 12usize.saturating_add(clen);
        let avail = total.min(data.len() - pos);

        let val = if tag == "IHDR" && clen >= 13 && pos + 8 + 13 <= data.len() {
            let w = read_u32_be(data, pos + 8).unwrap_or(0);
            let h = read_u32_be(data, pos + 12).unwrap_or(0);
            let depth = data[pos + 16];
            let ctype = data[pos + 17];
            dims = format!("PNG {w}x{h} {depth}b");
            format!("{w}x{h} d={depth} ct={ctype}")
        } else if tag == "tEXt" && clen > 0 && pos + 8 + clen <= data.len() {
            let txt = &data[pos + 8..pos + 8 + clen];
            let clean: String = txt
                .iter()
                .take(22)
                .map(|&b| if b == 0 { '=' } else if (0x20..=0x7E).contains(&b) { b as char } else { '.' })
                .collect();
            clean
        } else {
            format!("{clen} B payload")
        };

        let tone = match tag {
            "IHDR" => RegionTone::Header,
            "tEXt" | "iTXt" => RegionTone::StringLit,
            "IDAT" => RegionTone::Data,
            "IEND" => RegionTone::Magic,
            _ => RegionTone::Address,
        };

        regions.push(StructRegion {
            name: format!("chunk.{tag}"),
            offset: pos,
            len: avail,
            value: val,
            tone,
        });

        pos = pos.saturating_add(total);
        count += 1;
        if tag == "IEND" {
            break;
        }
    }

    FormatAnalysis {
        badge: dims.clone(),
        summary: format!("{dims}, {count} chunks, {} B", data.len()),
        regions,
    }
}

fn analyze_generic(data: &[u8]) -> FormatAnalysis {
    let mut regions = Vec::new();
    if data.len() >= 4 {
        regions.push(StructRegion {
            name: String::from("Header[0..4]"),
            offset: 0,
            len: 4,
            value: format!(
                "{:02X} {:02X} {:02X} {:02X}",
                data[0], data[1], data[2], data[3]
            ),
            tone: RegionTone::Magic,
        });
    }
    if data.len() >= 4 && &data[0..4] == b"HXVW" {
        if data.len() >= 0x20 {
            regions.push(StructRegion {
                name: String::from("f32.pi (LE)"),
                offset: 0x10,
                len: 4,
                value: String::from("3.141593"),
                tone: RegionTone::Data,
            });
            regions.push(StructRegion {
                name: String::from("f32.+Inf (LE)"),
                offset: 0x1C,
                len: 4,
                value: String::from("+Inf"),
                tone: RegionTone::Address,
            });
        }
        if data.len() >= 0x30 {
            regions.push(StructRegion {
                name: String::from("f64.pi (LE)"),
                offset: 0x20,
                len: 8,
                value: String::from("3.141592654"),
                tone: RegionTone::Data,
            });
        }
    }
    append_printable_strings(data, &mut regions, 12);
    let badge = if data.len() >= 4 && &data[0..4] == b"HXVW" {
        String::from("HXVW Vectors")
    } else if is_mostly_utf8_text(data) {
        String::from("UTF-8 Text")
    } else {
        String::from("RAW Binary")
    };
    FormatAnalysis {
        summary: format!("{badge}, {} B", data.len()),
        badge,
        regions,
    }
}

fn is_mostly_utf8_text(data: &[u8]) -> bool {
    if data.is_empty() {
        return false;
    }
    let sample = &data[..data.len().min(256)];
    let printable = sample
        .iter()
        .filter(|&&b| (0x20..=0x7E).contains(&b) || matches!(b, b'\n' | b'\r' | b'\t'))
        .count();
    printable * 100 >= sample.len() * 85
}

/// Scans `data` for printable ASCII strings (>= 5 bytes) and appends up to `max_strings` entries.
fn append_printable_strings(data: &[u8], out: &mut Vec<StructRegion>, max_strings: usize) {
    let mut found = 0usize;
    let mut i = 0usize;
    while i < data.len() && found < max_strings {
        if (0x20..=0x7E).contains(&data[i]) {
            let start = i;
            while i < data.len() && (0x20..=0x7E).contains(&data[i]) {
                i += 1;
            }
            let len = i - start;
            if len >= 5 {
                let s = core::str::from_utf8(&data[start..start + len.min(20)]).unwrap_or("");
                let val = if len > 20 {
                    format!("\"{s}...\"")
                } else {
                    format!("\"{s}\"")
                };
                out.push(StructRegion {
                    name: format!("str@0x{start:X}"),
                    offset: start,
                    len,
                    value: val,
                    tone: RegionTone::StringLit,
                });
                found += 1;
            }
        } else {
            i += 1;
        }
    }
}
