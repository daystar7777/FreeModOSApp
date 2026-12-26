//! Real NES / Famicom Core (MOS 6502 CPU + 2C02 PPU + APU + iNES Mappers 0/2/3).
//! 100% original MIT, freestanding `no_std + alloc`.

use alloc::vec::Vec;

use crate::cores::{CoreFault, CoreInput, AUDIO_SAMPLES_PER_FRAME};
use crate::input::ActionId;

pub const WIDTH: usize = 256;
pub const HEIGHT: usize = 240;
const CYCLES_PER_FRAME: u32 = 29_780;
const STATE_MAGIC: &[u8; 4] = b"NSST";

/// Authentic 2C02 64-color NES RGBX palette.
const NES_PALETTE: [u32; 64] = [
    0x626262, 0x001C95, 0x1904AC, 0x42009D, 0x61006B, 0x6E0025, 0x650500, 0x491E00,
    0x223700, 0x004900, 0x004F00, 0x004816, 0x00355E, 0x000000, 0x000000, 0x000000,
    0xABABAB, 0x0C4EDB, 0x3D2EFF, 0x7115F3, 0x9B0BB9, 0xB01262, 0xA92704, 0x894600,
    0x576600, 0x237F00, 0x008900, 0x008332, 0x006D90, 0x000000, 0x000000, 0x000000,
    0xFFFFFF, 0x57A5FF, 0x8287FF, 0xB46DFF, 0xDF60FF, 0xF863C6, 0xF8746D, 0xDE9020,
    0xB3AE00, 0x81C800, 0x56D522, 0x3DD36F, 0x3EC1C8, 0x4E4E4E, 0x000000, 0x000000,
    0xFFFFFF, 0xBEE0FF, 0xCDD4FF, 0xE0CAFF, 0xF1C4FF, 0xFCC4EF, 0xFDCACE, 0xF5D4AF,
    0xE6DF9C, 0xD3E99A, 0xC2EFA8, 0xB7EFC4, 0xB6EAE5, 0xB8B8B8, 0x000000, 0x000000,
];

pub struct NesCore {
    prg: Vec<u8>,
    chr: Vec<u8>,
    chr_is_ram: bool,
    mapper: u16,
    vertical_mirror: bool,
    prg_bank: usize,
    chr_bank: usize,

    // 6502 CPU
    ram: [u8; 0x800],
    a: u8,
    x: u8,
    y: u8,
    sp: u8,
    p: u8, // NV-BDIZC
    pc: u16,

    // 2C02 PPU
    ppu_ctrl: u8,
    ppu_mask: u8,
    ppu_status: u8,
    oam_addr: u8,
    oam: [u8; 256],
    vram: [u8; 0x800],
    palette_ram: [u8; 32],
    scroll_x: u8,
    scroll_y: u8,
    ppu_addr: u16,
    ppu_latch: bool,
    ppu_read_buf: u8,

    // Controller shift registers + APU pulse1 regs
    pad1_latched: u8,
    pad1_shift: u8,
    pad_strobe: bool,
    apu_p1_vol: u8,
    apu_p1_timer: u16,
    apu_enable: u8,
    audio_phase: u32,
}

impl NesCore {
    pub fn new(rom: &[u8]) -> Result<Self, CoreFault> {
        if rom.len() < 16 || &rom[0..4] != b"NES\x1a" {
            return Err(CoreFault::InvalidRom("Missing iNES 'NES\\x1a' header"));
        }
        let prg_banks = rom[4] as usize;
        let chr_banks = rom[5] as usize;
        let f6 = rom[6];
        let f7 = rom[7];
        let mapper = u16::from((f7 & 0xF0) | (f6 >> 4));
        if !matches!(mapper, 0 | 2 | 3) {
            return Err(CoreFault::UnsupportedMapper(mapper));
        }
        let trainer = if (f6 & 0x04) != 0 { 512 } else { 0 };
        let prg_bytes = prg_banks.max(1) * 16_384;
        let chr_bytes = chr_banks * 8_192;
        let prg_start = 16 + trainer;
        if prg_start + prg_bytes > rom.len() {
            return Err(CoreFault::InvalidRom("iNES PRG-ROM truncated"));
        }
        let prg = rom[prg_start..prg_start + prg_bytes].to_vec();
        let (chr, chr_is_ram) = if chr_bytes == 0 {
            (alloc::vec![0u8; 8_192], true)
        } else if prg_start + prg_bytes + chr_bytes <= rom.len() {
            (rom[prg_start + prg_bytes..prg_start + prg_bytes + chr_bytes].to_vec(), false)
        } else {
            return Err(CoreFault::InvalidRom("iNES CHR-ROM truncated"));
        };
        let mut core = Self {
            prg,
            chr,
            chr_is_ram,
            mapper,
            vertical_mirror: (f6 & 1) != 0,
            prg_bank: 0,
            chr_bank: 0,
            ram: [0; 0x800],
            a: 0,
            x: 0,
            y: 0,
            sp: 0xFD,
            p: 0x24,
            pc: 0x8000,
            ppu_ctrl: 0,
            ppu_mask: 0x1E,
            ppu_status: 0,
            oam_addr: 0,
            oam: [0xFF; 256],
            vram: [0; 0x800],
            palette_ram: [0; 32],
            scroll_x: 0,
            scroll_y: 0,
            ppu_addr: 0,
            ppu_latch: false,
            ppu_read_buf: 0,
            pad1_latched: 0,
            pad1_shift: 0,
            pad_strobe: false,
            apu_p1_vol: 0,
            apu_p1_timer: 0,
            apu_enable: 0,
            audio_phase: 0,
        };
        core.reset();
        Ok(core)
    }

    pub fn reset(&mut self) {
        self.ram = [0; 0x800];
        self.a = 0; self.x = 0; self.y = 0;
        self.sp = 0xFD; self.p = 0x24;
        self.prg_bank = 0; self.chr_bank = 0;
        self.ppu_ctrl = 0; self.ppu_status = 0;
        self.ppu_latch = false; self.ppu_addr = 0;
        self.oam = [0xFF; 256];
        self.vram = [0; 0x800];
        self.palette_ram = [0; 32];
        let lo = self.cpu_read(0xFFFC);
        let hi = self.cpu_read(0xFFFD);
        self.pc = u16::from_le_bytes([lo, hi]);
    }

    fn prg_read(&self, addr: u16) -> u8 {
        let bank_count = (self.prg.len() / 16_384).max(1);
        let off = if self.mapper == 2 {
            if addr < 0xC000 {
                (self.prg_bank % bank_count) * 16_384 + (addr as usize - 0x8000)
            } else {
                (bank_count - 1) * 16_384 + (addr as usize - 0xC000)
            }
        } else {
            (addr as usize - 0x8000) % self.prg.len()
        };
        self.prg[off]
    }

    fn mirror_nt(&self, addr: u16) -> usize {
        let a = (addr - 0x2000) & 0x0FFF;
        let table = a / 0x400;
        let off = (a % 0x400) as usize;
        let mapped = if self.vertical_mirror { table & 1 } else { table >> 1 };
        (mapped as usize) * 0x400 + off
    }

    fn ppu_read(&self, addr: u16) -> u8 {
        let a = addr & 0x3FFF;
        match a {
            0x0000..=0x1FFF => {
                let off = (self.chr_bank * 8192 + a as usize) % self.chr.len();
                self.chr[off]
            }
            0x2000..=0x3EFF => self.vram[self.mirror_nt(a)],
            0x3F00..=0x3FFF => {
                let mut i = (a & 0x1F) as usize;
                if i >= 16 && (i & 3) == 0 { i -= 16; }
                self.palette_ram[i] & 0x3F
            }
            _ => 0,
        }
    }

    fn ppu_write(&mut self, addr: u16, val: u8) {
        let a = addr & 0x3FFF;
        match a {
            0x0000..=0x1FFF => {
                if self.chr_is_ram {
                    let off = (a as usize) % self.chr.len();
                    self.chr[off] = val;
                }
            }
            0x2000..=0x3EFF => {
                let idx = self.mirror_nt(a);
                self.vram[idx] = val;
            }
            0x3F00..=0x3FFF => {
                let mut i = (a & 0x1F) as usize;
                if i >= 16 && (i & 3) == 0 { i -= 16; }
                self.palette_ram[i] = val & 0x3F;
            }
            _ => {}
        }
    }

    fn cpu_read(&mut self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x1FFF => self.ram[(addr & 0x07FF) as usize],
            0x2000..=0x3FFF => match addr & 7 {
                2 => {
                    let st = self.ppu_status;
                    self.ppu_status &= !0x80;
                    self.ppu_latch = false;
                    st
                }
                4 => self.oam[self.oam_addr as usize],
                7 => {
                    let a = self.ppu_addr;
                    let inc = if (self.ppu_ctrl & 0x04) != 0 { 32 } else { 1 };
                    self.ppu_addr = self.ppu_addr.wrapping_add(inc) & 0x3FFF;
                    if a >= 0x3F00 {
                        self.ppu_read(a)
                    } else {
                        let prev = self.ppu_read_buf;
                        self.ppu_read_buf = self.ppu_read(a);
                        prev
                    }
                }
                _ => 0,
            },
            0x4016 => {
                let bit = self.pad1_shift & 1;
                if !self.pad_strobe {
                    self.pad1_shift = (self.pad1_shift >> 1) | 0x80;
                }
                bit
            }
            0x8000..=0xFFFF => self.prg_read(addr),
            _ => 0,
        }
    }

    fn cpu_write(&mut self, addr: u16, val: u8) {
        match addr {
            0x0000..=0x1FFF => self.ram[(addr & 0x07FF) as usize] = val,
            0x2000..=0x3FFF => match addr & 7 {
                0 => self.ppu_ctrl = val,
                1 => self.ppu_mask = val,
                3 => self.oam_addr = val,
                4 => {
                    self.oam[self.oam_addr as usize] = val;
                    self.oam_addr = self.oam_addr.wrapping_add(1);
                }
                5 => {
                    if !self.ppu_latch { self.scroll_x = val; } else { self.scroll_y = val; }
                    self.ppu_latch = !self.ppu_latch;
                }
                6 => {
                    if !self.ppu_latch {
                        self.ppu_addr = (self.ppu_addr & 0x00FF) | (u16::from(val & 0x3F) << 8);
                    } else {
                        self.ppu_addr = (self.ppu_addr & 0xFF00) | u16::from(val);
                    }
                    self.ppu_latch = !self.ppu_latch;
                }
                7 => {
                    let a = self.ppu_addr;
                    self.ppu_write(a, val);
                    let inc = if (self.ppu_ctrl & 0x04) != 0 { 32 } else { 1 };
                    self.ppu_addr = self.ppu_addr.wrapping_add(inc) & 0x3FFF;
                }
                _ => {}
            },
            0x4000 => self.apu_p1_vol = val & 0x0F,
            0x4002 => self.apu_p1_timer = (self.apu_p1_timer & 0x0700) | u16::from(val),
            0x4003 => self.apu_p1_timer = (self.apu_p1_timer & 0x00FF) | (u16::from(val & 0x07) << 8),
            0x4014 => {
                let page = u16::from(val) << 8;
                for i in 0..256u16 {
                    let b = self.cpu_read(page.wrapping_add(i));
                    self.oam[self.oam_addr as usize] = b;
                    self.oam_addr = self.oam_addr.wrapping_add(1);
                }
            }
            0x4015 => self.apu_enable = val,
            0x4016 => {
                self.pad_strobe = (val & 1) != 0;
                if self.pad_strobe {
                    self.pad1_shift = self.pad1_latched;
                }
            }
            0x8000..=0xFFFF => match self.mapper {
                2 => self.prg_bank = val as usize,
                3 => self.chr_bank = val as usize,
                _ => {}
            },
            _ => {}
        }
    }

    fn fetch8(&mut self) -> u8 { let v = self.cpu_read(self.pc); self.pc = self.pc.wrapping_add(1); v }
    fn fetch16(&mut self) -> u16 { let lo = self.fetch8(); let hi = self.fetch8(); u16::from_le_bytes([lo, hi]) }
    fn push(&mut self, v: u8) { self.ram[0x100 + self.sp as usize] = v; self.sp = self.sp.wrapping_sub(1); }
    fn pop(&mut self) -> u8 { self.sp = self.sp.wrapping_add(1); self.ram[0x100 + self.sp as usize] }
    fn set_zn(&mut self, v: u8) {
        self.p = (self.p & !0x82) | (if v == 0 { 0x02 } else { 0 }) | (v & 0x80);
    }

    fn trigger_nmi(&mut self) {
        let pc = self.pc;
        self.push((pc >> 8) as u8);
        self.push(pc as u8);
        self.push((self.p & !0x10) | 0x20);
        self.p |= 0x04;
        let lo = self.cpu_read(0xFFFA);
        let hi = self.cpu_read(0xFFFB);
        self.pc = u16::from_le_bytes([lo, hi]);
    }

    fn addr_zp(&mut self) -> u16 { u16::from(self.fetch8()) }
    fn addr_zpx(&mut self) -> u16 { u16::from(self.fetch8().wrapping_add(self.x)) }
    fn addr_zpy(&mut self) -> u16 { u16::from(self.fetch8().wrapping_add(self.y)) }
    fn addr_abs(&mut self) -> u16 { self.fetch16() }
    fn addr_absx(&mut self) -> u16 { self.fetch16().wrapping_add(u16::from(self.x)) }
    fn addr_absy(&mut self) -> u16 { self.fetch16().wrapping_add(u16::from(self.y)) }
    fn addr_indx(&mut self) -> u16 {
        let zp = self.fetch8().wrapping_add(self.x);
        let lo = self.ram[zp as usize];
        let hi = self.ram[zp.wrapping_add(1) as usize];
        u16::from_le_bytes([lo, hi])
    }
    fn addr_indy(&mut self) -> u16 {
        let zp = self.fetch8();
        let lo = self.ram[zp as usize];
        let hi = self.ram[zp.wrapping_add(1) as usize];
        u16::from_le_bytes([lo, hi]).wrapping_add(u16::from(self.y))
    }

    fn branch(&mut self, cond: bool) -> u32 {
        let rel = self.fetch8() as i8;
        if cond {
            self.pc = self.pc.wrapping_add(rel as i16 as u16);
            3
        } else {
            2
        }
    }

    fn adc(&mut self, v: u8) {
        let c = u16::from(self.p & 1);
        let sum = u16::from(self.a) + u16::from(v) + c;
        let res = sum as u8;
        let ov = (!(self.a ^ v) & (self.a ^ res) & 0x80) != 0;
        self.p = (self.p & !0x41) | u8::from(sum > 0xFF) | (if ov { 0x40 } else { 0 });
        self.a = res;
        self.set_zn(res);
    }

    fn cmp(&mut self, reg: u8, v: u8) {
        let (diff, borrow) = reg.overflowing_sub(v);
        self.p = (self.p & !1) | u8::from(!borrow);
        self.set_zn(diff);
    }

    fn step_cpu(&mut self) -> u32 {
        let op = self.fetch8();
        match op {
            0xEA => 2, // NOP
            0x18 => { self.p &= !0x01; 2 }
            0x38 => { self.p |= 0x01; 2 }
            0x58 => { self.p &= !0x04; 2 }
            0x78 => { self.p |= 0x04; 2 }
            0xB8 => { self.p &= !0x40; 2 }
            0xD8 => { self.p &= !0x08; 2 }
            0xF8 => { self.p |= 0x08; 2 }

            // Loads
            0xA9 => { let v = self.fetch8(); self.a = v; self.set_zn(v); 2 }
            0xA5 => { let a = self.addr_zp(); let v = self.cpu_read(a); self.a = v; self.set_zn(v); 3 }
            0xB5 => { let a = self.addr_zpx(); let v = self.cpu_read(a); self.a = v; self.set_zn(v); 4 }
            0xAD => { let a = self.addr_abs(); let v = self.cpu_read(a); self.a = v; self.set_zn(v); 4 }
            0xBD => { let a = self.addr_absx(); let v = self.cpu_read(a); self.a = v; self.set_zn(v); 4 }
            0xB9 => { let a = self.addr_absy(); let v = self.cpu_read(a); self.a = v; self.set_zn(v); 4 }
            0xA1 => { let a = self.addr_indx(); let v = self.cpu_read(a); self.a = v; self.set_zn(v); 6 }
            0xB1 => { let a = self.addr_indy(); let v = self.cpu_read(a); self.a = v; self.set_zn(v); 5 }

            0xA2 => { let v = self.fetch8(); self.x = v; self.set_zn(v); 2 }
            0xA6 => { let a = self.addr_zp(); let v = self.cpu_read(a); self.x = v; self.set_zn(v); 3 }
            0xB6 => { let a = self.addr_zpy(); let v = self.cpu_read(a); self.x = v; self.set_zn(v); 4 }
            0xAE => { let a = self.addr_abs(); let v = self.cpu_read(a); self.x = v; self.set_zn(v); 4 }
            0xBE => { let a = self.addr_absy(); let v = self.cpu_read(a); self.x = v; self.set_zn(v); 4 }
            0xA0 => { let v = self.fetch8(); self.y = v; self.set_zn(v); 2 }
            0xA4 => { let a = self.addr_zp(); let v = self.cpu_read(a); self.y = v; self.set_zn(v); 3 }
            0xB4 => { let a = self.addr_zpx(); let v = self.cpu_read(a); self.y = v; self.set_zn(v); 4 }
            0xAC => { let a = self.addr_abs(); let v = self.cpu_read(a); self.y = v; self.set_zn(v); 4 }
            0xBC => { let a = self.addr_absx(); let v = self.cpu_read(a); self.y = v; self.set_zn(v); 4 }

            // Stores
            0x85 => { let a = self.addr_zp(); self.cpu_write(a, self.a); 3 }
            0x95 => { let a = self.addr_zpx(); self.cpu_write(a, self.a); 4 }
            0x8D => { let a = self.addr_abs(); self.cpu_write(a, self.a); 4 }
            0x9D => { let a = self.addr_absx(); self.cpu_write(a, self.a); 5 }
            0x99 => { let a = self.addr_absy(); self.cpu_write(a, self.a); 5 }
            0x81 => { let a = self.addr_indx(); self.cpu_write(a, self.a); 6 }
            0x91 => { let a = self.addr_indy(); self.cpu_write(a, self.a); 6 }
            0x86 => { let a = self.addr_zp(); self.cpu_write(a, self.x); 3 }
            0x96 => { let a = self.addr_zpy(); self.cpu_write(a, self.x); 4 }
            0x8E => { let a = self.addr_abs(); self.cpu_write(a, self.x); 4 }
            0x84 => { let a = self.addr_zp(); self.cpu_write(a, self.y); 3 }
            0x94 => { let a = self.addr_zpx(); self.cpu_write(a, self.y); 4 }
            0x8C => { let a = self.addr_abs(); self.cpu_write(a, self.y); 4 }

            // Transfers & Stack
            0xAA => { self.x = self.a; self.set_zn(self.x); 2 }
            0xA8 => { self.y = self.a; self.set_zn(self.y); 2 }
            0x8A => { self.a = self.x; self.set_zn(self.a); 2 }
            0x98 => { self.a = self.y; self.set_zn(self.a); 2 }
            0x9A => { self.sp = self.x; 2 }
            0xBA => { self.x = self.sp; self.set_zn(self.x); 2 }
            0x48 => { self.push(self.a); 3 }
            0x68 => { self.a = self.pop(); self.set_zn(self.a); 4 }
            0x08 => { self.push(self.p | 0x30); 3 }
            0x28 => { self.p = (self.pop() & !0x10) | 0x20; 4 }

            // Inc / Dec
            0xE8 => { self.x = self.x.wrapping_add(1); self.set_zn(self.x); 2 }
            0xC8 => { self.y = self.y.wrapping_add(1); self.set_zn(self.y); 2 }
            0xCA => { self.x = self.x.wrapping_sub(1); self.set_zn(self.x); 2 }
            0x88 => { self.y = self.y.wrapping_sub(1); self.set_zn(self.y); 2 }
            0xE6 => { let a = self.addr_zp(); let v = self.cpu_read(a).wrapping_add(1); self.cpu_write(a, v); self.set_zn(v); 5 }
            0xF6 => { let a = self.addr_zpx(); let v = self.cpu_read(a).wrapping_add(1); self.cpu_write(a, v); self.set_zn(v); 6 }
            0xEE => { let a = self.addr_abs(); let v = self.cpu_read(a).wrapping_add(1); self.cpu_write(a, v); self.set_zn(v); 6 }
            0xFE => { let a = self.addr_absx(); let v = self.cpu_read(a).wrapping_add(1); self.cpu_write(a, v); self.set_zn(v); 7 }
            0xC6 => { let a = self.addr_zp(); let v = self.cpu_read(a).wrapping_sub(1); self.cpu_write(a, v); self.set_zn(v); 5 }
            0xD6 => { let a = self.addr_zpx(); let v = self.cpu_read(a).wrapping_sub(1); self.cpu_write(a, v); self.set_zn(v); 6 }
            0xCE => { let a = self.addr_abs(); let v = self.cpu_read(a).wrapping_sub(1); self.cpu_write(a, v); self.set_zn(v); 6 }
            0xDE => { let a = self.addr_absx(); let v = self.cpu_read(a).wrapping_sub(1); self.cpu_write(a, v); self.set_zn(v); 7 }

            // ALU (complete official 6502 addressing modes for cc65/ASM homebrew)
            0x69 => { let v = self.fetch8(); self.adc(v); 2 }
            0x65 => { let a = self.addr_zp(); let v = self.cpu_read(a); self.adc(v); 3 }
            0x75 => { let a = self.addr_zpx(); let v = self.cpu_read(a); self.adc(v); 4 }
            0x6D => { let a = self.addr_abs(); let v = self.cpu_read(a); self.adc(v); 4 }
            0x7D => { let a = self.addr_absx(); let v = self.cpu_read(a); self.adc(v); 4 }
            0x79 => { let a = self.addr_absy(); let v = self.cpu_read(a); self.adc(v); 4 }
            0x61 => { let a = self.addr_indx(); let v = self.cpu_read(a); self.adc(v); 6 }
            0x71 => { let a = self.addr_indy(); let v = self.cpu_read(a); self.adc(v); 5 }

            0xE9 => { let v = self.fetch8(); self.adc(!v); 2 }
            0xE5 => { let a = self.addr_zp(); let v = self.cpu_read(a); self.adc(!v); 3 }
            0xF5 => { let a = self.addr_zpx(); let v = self.cpu_read(a); self.adc(!v); 4 }
            0xED => { let a = self.addr_abs(); let v = self.cpu_read(a); self.adc(!v); 4 }
            0xFD => { let a = self.addr_absx(); let v = self.cpu_read(a); self.adc(!v); 4 }
            0xF9 => { let a = self.addr_absy(); let v = self.cpu_read(a); self.adc(!v); 4 }
            0xE1 => { let a = self.addr_indx(); let v = self.cpu_read(a); self.adc(!v); 6 }
            0xF1 => { let a = self.addr_indy(); let v = self.cpu_read(a); self.adc(!v); 5 }

            0x29 => { self.a &= self.fetch8(); self.set_zn(self.a); 2 }
            0x25 => { let a = self.addr_zp(); self.a &= self.cpu_read(a); self.set_zn(self.a); 3 }
            0x35 => { let a = self.addr_zpx(); self.a &= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x2D => { let a = self.addr_abs(); self.a &= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x3D => { let a = self.addr_absx(); self.a &= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x39 => { let a = self.addr_absy(); self.a &= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x21 => { let a = self.addr_indx(); self.a &= self.cpu_read(a); self.set_zn(self.a); 6 }
            0x31 => { let a = self.addr_indy(); self.a &= self.cpu_read(a); self.set_zn(self.a); 5 }

            0x09 => { self.a |= self.fetch8(); self.set_zn(self.a); 2 }
            0x05 => { let a = self.addr_zp(); self.a |= self.cpu_read(a); self.set_zn(self.a); 3 }
            0x15 => { let a = self.addr_zpx(); self.a |= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x0D => { let a = self.addr_abs(); self.a |= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x1D => { let a = self.addr_absx(); self.a |= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x19 => { let a = self.addr_absy(); self.a |= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x01 => { let a = self.addr_indx(); self.a |= self.cpu_read(a); self.set_zn(self.a); 6 }
            0x11 => { let a = self.addr_indy(); self.a |= self.cpu_read(a); self.set_zn(self.a); 5 }

            0x49 => { self.a ^= self.fetch8(); self.set_zn(self.a); 2 }
            0x45 => { let a = self.addr_zp(); self.a ^= self.cpu_read(a); self.set_zn(self.a); 3 }
            0x55 => { let a = self.addr_zpx(); self.a ^= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x4D => { let a = self.addr_abs(); self.a ^= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x5D => { let a = self.addr_absx(); self.a ^= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x59 => { let a = self.addr_absy(); self.a ^= self.cpu_read(a); self.set_zn(self.a); 4 }
            0x41 => { let a = self.addr_indx(); self.a ^= self.cpu_read(a); self.set_zn(self.a); 6 }
            0x51 => { let a = self.addr_indy(); self.a ^= self.cpu_read(a); self.set_zn(self.a); 5 }

            0x24 => { let a = self.addr_zp(); let v = self.cpu_read(a); self.p = (self.p & !0xC2) | (v & 0xC0) | if (self.a & v) == 0 { 2 } else { 0 }; 3 }
            0x2C => { let a = self.addr_abs(); let v = self.cpu_read(a); self.p = (self.p & !0xC2) | (v & 0xC0) | if (self.a & v) == 0 { 2 } else { 0 }; 4 }

            // Shifts (Accumulator + Memory RMW)
            0x0A => { self.p = (self.p & !1) | (self.a >> 7); self.a <<= 1; self.set_zn(self.a); 2 }
            0x06 | 0x16 | 0x0E | 0x1E => {
                let a = match op { 0x06 => self.addr_zp(), 0x16 => self.addr_zpx(), 0x0E => self.addr_abs(), _ => self.addr_absx() };
                let mut v = self.cpu_read(a); self.p = (self.p & !1) | (v >> 7); v <<= 1; self.cpu_write(a, v); self.set_zn(v); 5
            }
            0x4A => { self.p = (self.p & !1) | (self.a & 1); self.a >>= 1; self.set_zn(self.a); 2 }
            0x46 | 0x56 | 0x4E | 0x5E => {
                let a = match op { 0x46 => self.addr_zp(), 0x56 => self.addr_zpx(), 0x4E => self.addr_abs(), _ => self.addr_absx() };
                let mut v = self.cpu_read(a); self.p = (self.p & !1) | (v & 1); v >>= 1; self.cpu_write(a, v); self.set_zn(v); 5
            }
            0x2A => { let c = self.p & 1; self.p = (self.p & !1) | (self.a >> 7); self.a = (self.a << 1) | c; self.set_zn(self.a); 2 }
            0x26 | 0x36 | 0x2E | 0x3E => {
                let a = match op { 0x26 => self.addr_zp(), 0x36 => self.addr_zpx(), 0x2E => self.addr_abs(), _ => self.addr_absx() };
                let c = self.p & 1; let mut v = self.cpu_read(a); self.p = (self.p & !1) | (v >> 7); v = (v << 1) | c; self.cpu_write(a, v); self.set_zn(v); 5
            }
            0x6A => { let c = (self.p & 1) << 7; self.p = (self.p & !1) | (self.a & 1); self.a = (self.a >> 1) | c; self.set_zn(self.a); 2 }
            0x66 | 0x76 | 0x6E | 0x7E => {
                let a = match op { 0x66 => self.addr_zp(), 0x76 => self.addr_zpx(), 0x6E => self.addr_abs(), _ => self.addr_absx() };
                let c = (self.p & 1) << 7; let mut v = self.cpu_read(a); self.p = (self.p & !1) | (v & 1); v = (v >> 1) | c; self.cpu_write(a, v); self.set_zn(v); 5
            }

            // Compare (all addressing modes)
            0xC9 => { let v = self.fetch8(); self.cmp(self.a, v); 2 }
            0xC5 => { let a = self.addr_zp(); let v = self.cpu_read(a); self.cmp(self.a, v); 3 }
            0xD5 => { let a = self.addr_zpx(); let v = self.cpu_read(a); self.cmp(self.a, v); 4 }
            0xCD => { let a = self.addr_abs(); let v = self.cpu_read(a); self.cmp(self.a, v); 4 }
            0xDD => { let a = self.addr_absx(); let v = self.cpu_read(a); self.cmp(self.a, v); 4 }
            0xD9 => { let a = self.addr_absy(); let v = self.cpu_read(a); self.cmp(self.a, v); 4 }
            0xC1 => { let a = self.addr_indx(); let v = self.cpu_read(a); self.cmp(self.a, v); 6 }
            0xD1 => { let a = self.addr_indy(); let v = self.cpu_read(a); self.cmp(self.a, v); 5 }
            0xE0 => { let v = self.fetch8(); self.cmp(self.x, v); 2 }
            0xE4 => { let a = self.addr_zp(); let v = self.cpu_read(a); self.cmp(self.x, v); 3 }
            0xEC => { let a = self.addr_abs(); let v = self.cpu_read(a); self.cmp(self.x, v); 4 }
            0xC0 => { let v = self.fetch8(); self.cmp(self.y, v); 2 }
            0xC4 => { let a = self.addr_zp(); let v = self.cpu_read(a); self.cmp(self.y, v); 3 }
            0xCC => { let a = self.addr_abs(); let v = self.cpu_read(a); self.cmp(self.y, v); 4 }

            // Branches
            0x10 => self.branch((self.p & 0x80) == 0),
            0x30 => self.branch((self.p & 0x80) != 0),
            0x50 => self.branch((self.p & 0x40) == 0),
            0x70 => self.branch((self.p & 0x40) != 0),
            0x90 => self.branch((self.p & 0x01) == 0),
            0xB0 => self.branch((self.p & 0x01) != 0),
            0xD0 => self.branch((self.p & 0x02) == 0),
            0xF0 => self.branch((self.p & 0x02) != 0),

            // Jumps & Subroutines
            0x4C => { self.pc = self.fetch16(); 3 }
            0x6C => {
                let ptr = self.fetch16();
                let lo = self.cpu_read(ptr);
                let hi = self.cpu_read((ptr & 0xFF00) | ((ptr + 1) & 0x00FF));
                self.pc = u16::from_le_bytes([lo, hi]);
                5
            }
            0x20 => {
                let dst = self.fetch16();
                let ret = self.pc.wrapping_sub(1);
                self.push((ret >> 8) as u8);
                self.push(ret as u8);
                self.pc = dst;
                6
            }
            0x60 => {
                let lo = self.pop();
                let hi = self.pop();
                self.pc = u16::from_le_bytes([lo, hi]).wrapping_add(1);
                6
            }
            0x40 => {
                self.p = (self.pop() & !0x10) | 0x20;
                let lo = self.pop();
                let hi = self.pop();
                self.pc = u16::from_le_bytes([lo, hi]);
                6
            }
            _ => 2,
        }
    }

    fn render_ppu(&self, fb_rgbx: &mut Vec<u32>) {
        fb_rgbx.resize(WIDTH * HEIGHT, 0);
        let backdrop = NES_PALETTE[(self.palette_ram[0] & 0x3F) as usize];
        fb_rgbx.fill(backdrop);

        let bg_pattern = if (self.ppu_ctrl & 0x10) != 0 { 0x1000u16 } else { 0x0000u16 };
        let sp_pattern = if (self.ppu_ctrl & 0x08) != 0 { 0x1000u16 } else { 0x0000u16 };

        // Background nametable rendering
        if (self.ppu_mask & 0x08) != 0 {
            for ty in 0..30usize {
                for tx in 0..32usize {
                    let tile = self.ppu_read(0x2000 + (ty * 32 + tx) as u16) as u16;
                    let attr = self.ppu_read(0x23C0 + ((ty / 4) * 8 + (tx / 4)) as u16);
                    let shift = ((ty & 2) * 2) + (tx & 2);
                    let pal_idx = ((attr >> shift) & 3) as usize;
                    let pat = bg_pattern + tile * 16;
                    for row in 0..8usize {
                        let py = (ty * 8 + row).wrapping_sub(self.scroll_y as usize);
                        if py >= HEIGHT { continue; }
                        let lo = self.ppu_read(pat + row as u16);
                        let hi = self.ppu_read(pat + 8 + row as u16);
                        for col in 0..8usize {
                            let px = (tx * 8 + col).wrapping_sub(self.scroll_x as usize);
                            if px >= WIDTH { continue; }
                            let bit = 7 - col;
                            let cid = (((hi >> bit) & 1) << 1) | ((lo >> bit) & 1);
                            if cid != 0 {
                                let pcol = self.palette_ram[(pal_idx * 4 + cid as usize) & 0x1F] & 0x3F;
                                fb_rgbx[py * WIDTH + px] = NES_PALETTE[pcol as usize];
                            }
                        }
                    }
                }
            }
        }

        // 64 OAM Sprites (8x8)
        if (self.ppu_mask & 0x10) != 0 {
            for i in (0..64usize).rev() {
                let sy = (self.oam[i * 4] as usize) + 1;
                if sy >= HEIGHT { continue; }
                let tile = self.oam[i * 4 + 1] as u16;
                let attr = self.oam[i * 4 + 2];
                let sx = self.oam[i * 4 + 3] as usize;
                let pal_idx = (attr & 3) as usize;
                let flip_h = (attr & 0x40) != 0;
                let flip_v = (attr & 0x80) != 0;
                let pat = sp_pattern + tile * 16;
                for row in 0..8usize {
                    let py = sy + row;
                    if py >= HEIGHT { continue; }
                    let r = if flip_v { 7 - row } else { row };
                    let lo = self.ppu_read(pat + r as u16);
                    let hi = self.ppu_read(pat + 8 + r as u16);
                    for col in 0..8usize {
                        let px = sx + col;
                        if px >= WIDTH { continue; }
                        let bit = if flip_h { col } else { 7 - col };
                        let cid = (((hi >> bit) & 1) << 1) | ((lo >> bit) & 1);
                        if cid != 0 {
                            let pcol = self.palette_ram[16 + pal_idx * 4 + cid as usize] & 0x3F;
                            fb_rgbx[py * WIDTH + px] = NES_PALETTE[pcol as usize];
                        }
                    }
                }
            }
        }
    }

    pub fn step_frame(
        &mut self,
        input: CoreInput,
        fb_rgbx: &mut Vec<u32>,
        audio_stereo: &mut Vec<i16>,
    ) -> Result<(), CoreFault> {
        // NES standard 8-bit serial controller order: A, B, Select(Coin), Start, Up, Down, Left, Right
        let mut pad = 0u8;
        if input.pressed(ActionId::BtnA)   { pad |= 1 << 0; }
        if input.pressed(ActionId::BtnB)   { pad |= 1 << 1; }
        if input.pressed(ActionId::Coin1)  { pad |= 1 << 2; }
        if input.pressed(ActionId::Start1) { pad |= 1 << 3; }
        if input.pressed(ActionId::Up)     { pad |= 1 << 4; }
        if input.pressed(ActionId::Down)   { pad |= 1 << 5; }
        if input.pressed(ActionId::Left)   { pad |= 1 << 6; }
        if input.pressed(ActionId::Right)  { pad |= 1 << 7; }
        self.pad1_latched = pad;
        if self.pad_strobe {
            self.pad1_shift = pad;
        }

        self.ppu_status &= !0x80;
        let mut cyc = 0u32;
        while cyc < CYCLES_PER_FRAME - 2270 {
            cyc += self.step_cpu();
        }
        // Enter VBlank & raise NMI if enabled
        self.ppu_status |= 0x80;
        if (self.ppu_ctrl & 0x80) != 0 {
            self.trigger_nmi();
        }
        while cyc < CYCLES_PER_FRAME {
            cyc += self.step_cpu();
        }

        self.render_ppu(fb_rgbx);

        // Pulse channel 1 synthesis at 48 kHz
        audio_stereo.clear();
        audio_stereo.reserve(AUDIO_SAMPLES_PER_FRAME * 2);
        let on = (self.apu_enable & 1) != 0 && self.apu_p1_vol > 0 && self.apu_p1_timer >= 8;
        let hz = if on { (1_789_773u32 / (16 * (u32::from(self.apu_p1_timer) + 1))).clamp(55, 4500) } else { 440 };
        let half = (48_000 / (hz * 2)).max(4);
        let amp = i16::from(self.apu_p1_vol) * 320;
        for _ in 0..AUDIO_SAMPLES_PER_FRAME {
            let s = if on {
                self.audio_phase = (self.audio_phase + 1) % (half * 2);
                if self.audio_phase < half { amp } else { -amp }
            } else {
                0
            };
            audio_stereo.push(s);
            audio_stereo.push(s);
        }
        Ok(())
    }

    pub fn save_state(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + 0x800 * 2 + 256 + 32 + 32);
        out.extend_from_slice(STATE_MAGIC);
        out.extend_from_slice(&self.ram);
        out.extend_from_slice(&self.vram);
        out.extend_from_slice(&self.oam);
        out.extend_from_slice(&self.palette_ram);
        out.extend_from_slice(&[
            self.a, self.x, self.y, self.sp, self.p, self.ppu_ctrl, self.ppu_mask,
            self.ppu_status, self.oam_addr, self.scroll_x, self.scroll_y,
            u8::from(self.ppu_latch), self.prg_bank as u8, self.chr_bank as u8,
            self.apu_p1_vol, self.apu_enable,
        ]);
        out.extend_from_slice(&self.pc.to_le_bytes());
        out.extend_from_slice(&self.ppu_addr.to_le_bytes());
        out.extend_from_slice(&self.apu_p1_timer.to_le_bytes());
        out
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), &'static str> {
        let expect = 4 + 0x800 * 2 + 256 + 32 + 16 + 6;
        if data.len() != expect || &data[0..4] != STATE_MAGIC {
            return Err("Invalid NES save state");
        }
        let mut p = 4;
        self.ram.copy_from_slice(&data[p..p + 0x800]); p += 0x800;
        self.vram.copy_from_slice(&data[p..p + 0x800]); p += 0x800;
        self.oam.copy_from_slice(&data[p..p + 256]); p += 256;
        self.palette_ram.copy_from_slice(&data[p..p + 32]); p += 32;
        self.a = data[p]; self.x = data[p + 1]; self.y = data[p + 2];
        self.sp = data[p + 3]; self.p = data[p + 4]; self.ppu_ctrl = data[p + 5];
        self.ppu_mask = data[p + 6]; self.ppu_status = data[p + 7];
        self.oam_addr = data[p + 8]; self.scroll_x = data[p + 9];
        self.scroll_y = data[p + 10]; self.ppu_latch = data[p + 11] != 0;
        self.prg_bank = data[p + 12] as usize; self.chr_bank = data[p + 13] as usize;
        self.apu_p1_vol = data[p + 14]; self.apu_enable = data[p + 15];
        p += 16;
        self.pc = u16::from_le_bytes([data[p], data[p + 1]]);
        self.ppu_addr = u16::from_le_bytes([data[p + 2], data[p + 3]]);
        self.apu_p1_timer = u16::from_le_bytes([data[p + 4], data[p + 5]]);
        Ok(())
    }
}
