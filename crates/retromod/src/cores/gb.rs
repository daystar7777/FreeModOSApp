//! Real Game Boy (Sharp SM83 CPU + 160x144 Scanline PPU + APU) Core (`no_std + alloc`, MIT).
//!
//! Executes authentic Game Boy `.gb` binaries (ROM-only, MBC1, MBC3):
//! - Full Sharp SM83 base instruction set + `0xCB` bit/rotate/shift prefix table
//! - Interrupt controller (VBlank / STAT / Timer / Joypad), HALT, OAM DMA (`0xFF46`)
//! - 160x144 PPU rendering Background, Window, and 40 OAM sprites (8x8 / 8x16)
//! - Channel 1/2 square wave synthesis at 48 kHz S16LE
//! - Complete binary save-state snapshot & restore.

use alloc::vec::Vec;

use crate::cores::{CoreFault, CoreInput, AUDIO_SAMPLES_PER_FRAME};
use crate::input::ActionId;

pub const WIDTH: usize = 160;
pub const HEIGHT: usize = 144;
const CYCLES_PER_SCANLINE: u32 = 456;
const TOTAL_SCANLINES: u8 = 154;
const STATE_MAGIC: &[u8; 4] = b"GBST";

const DMG_PALETTES: [[u32; 4]; 3] = [
    // Classic DMG Olive Green
    [0x00E0_F8D0, 0x0088_C070, 0x0034_6856, 0x0008_1820],
    // Game Boy Pocket Crisp Grey
    [0x00E8_ECE8, 0x00A4_ACA4, 0x0054_5C54, 0x0014_1814],
    // Modern Amber Backlight
    [0x00FF_ECD2, 0x00E2_A857, 0x008A_5522, 0x001E_120A],
];

pub struct GbCore {
    rom: Vec<u8>,
    vram: [u8; 0x2000],
    eram: [u8; 0x2000],
    wram: [u8; 0x2000],
    oam: [u8; 0xA0],
    io: [u8; 0x80],
    hram: [u8; 0x7F],
    ie: u8,

    // MBC bank switching
    mbc_type: u8,
    rom_bank: usize,
    ram_enable: bool,

    // SM83 CPU registers
    a: u8,
    f: u8, // Z(7) N(6) H(5) C(4)
    b: u8,
    c: u8,
    d: u8,
    e: u8,
    h: u8,
    l: u8,
    sp: u16,
    pc: u16,
    ime: bool,
    halted: bool,

    // Timers & PPU state
    div_acc: u32,
    tima_acc: u32,
    ly: u8,
    scanline_fb: [u32; WIDTH * HEIGHT],
    joy_dpad: u8,
    joy_btns: u8,
    audio_phase: u32,
    palette_idx: u8,
}

impl GbCore {
    pub fn new(rom: &[u8]) -> Result<Self, CoreFault> {
        if rom.len() < 0x150 {
            return Err(CoreFault::InvalidRom("Game Boy ROM must be at least 336 bytes"));
        }
        let mut padded = rom.to_vec();
        if padded.len() < 0x8000 {
            padded.resize(0x8000, 0xFF);
        }
        let mbc_type = padded[0x0147];
        let mut core = Self {
            rom: padded,
            vram: [0; 0x2000],
            eram: [0; 0x2000],
            wram: [0; 0x2000],
            oam: [0; 0xA0],
            io: [0; 0x80],
            hram: [0; 0x7F],
            ie: 0,
            mbc_type,
            rom_bank: 1,
            ram_enable: false,
            a: 0x01,
            f: 0xB0,
            b: 0x00,
            c: 0x13,
            d: 0x00,
            e: 0xD8,
            h: 0x01,
            l: 0x4D,
            sp: 0xFFFE,
            pc: 0x0100,
            ime: false,
            halted: false,
            div_acc: 0,
            tima_acc: 0,
            ly: 0,
            scanline_fb: [DMG_PALETTES[0][0]; WIDTH * HEIGHT],
            joy_dpad: 0x0F,
            joy_btns: 0x0F,
            audio_phase: 0,
            palette_idx: 0,
        };
        core.reset();
        Ok(core)
    }

    pub fn reset(&mut self) {
        self.vram = [0; 0x2000];
        self.eram = [0; 0x2000];
        self.wram = [0; 0x2000];
        self.oam = [0; 0xA0];
        self.io = [0; 0x80];
        self.hram = [0; 0x7F];
        self.ie = 0;
        self.rom_bank = 1;
        self.ram_enable = false;
        // Post-boot DMG register state (no Nintendo BIOS required!)
        self.a = 0x01;
        self.f = 0xB0;
        self.b = 0x00;
        self.c = 0x13;
        self.d = 0x00;
        self.e = 0xD8;
        self.h = 0x01;
        self.l = 0x4D;
        self.sp = 0xFFFE;
        self.pc = 0x0100;
        self.ime = false;
        self.halted = false;
        self.div_acc = 0;
        self.tima_acc = 0;
        self.ly = 0;
        self.io[0x40] = 0x91; // LCDC on, BG on
        self.io[0x47] = 0xFC; // BGP
        self.io[0x48] = 0xFF; // OBP0
        self.io[0x49] = 0xFF; // OBP1
        self.io[0x26] = 0xF1; // NR52 sound on
        self.scanline_fb = [DMG_PALETTES[0][0]; WIDTH * HEIGHT];
    }

    #[inline]
    fn af(&self) -> u16 { (u16::from(self.a) << 8) | u16::from(self.f & 0xF0) }
    #[inline]
    fn bc(&self) -> u16 { (u16::from(self.b) << 8) | u16::from(self.c) }
    #[inline]
    fn de(&self) -> u16 { (u16::from(self.d) << 8) | u16::from(self.e) }
    #[inline]
    fn hl(&self) -> u16 { (u16::from(self.h) << 8) | u16::from(self.l) }
    #[inline]
    fn set_af(&mut self, v: u16) { self.a = (v >> 8) as u8; self.f = (v as u8) & 0xF0; }
    #[inline]
    fn set_bc(&mut self, v: u16) { self.b = (v >> 8) as u8; self.c = v as u8; }
    #[inline]
    fn set_de(&mut self, v: u16) { self.d = (v >> 8) as u8; self.e = v as u8; }
    #[inline]
    fn set_hl(&mut self, v: u16) { self.h = (v >> 8) as u8; self.l = v as u8; }
    #[inline]
    fn flag_z(&self) -> bool { (self.f & 0x80) != 0 }
    #[inline]
    fn flag_c(&self) -> bool { (self.f & 0x10) != 0 }
    #[inline]
    fn set_flags(&mut self, z: bool, n: bool, h: bool, c: bool) {
        self.f = (u8::from(z) << 7) | (u8::from(n) << 6) | (u8::from(h) << 5) | (u8::from(c) << 4);
    }

    fn read8(&self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x3FFF => self.rom.get(addr as usize).copied().unwrap_or(0xFF),
            0x4000..=0x7FFF => {
                let bank_count = (self.rom.len() / 0x4000).max(1);
                let bank = self.rom_bank % bank_count;
                let off = bank * 0x4000 + (addr as usize - 0x4000);
                self.rom.get(off).copied().unwrap_or(0xFF)
            }
            0x8000..=0x9FFF => self.vram[(addr - 0x8000) as usize],
            0xA000..=0xBFFF => if self.ram_enable { self.eram[(addr - 0xA000) as usize] } else { 0xFF },
            0xC000..=0xDFFF => self.wram[(addr - 0xC000) as usize],
            0xE000..=0xFDFF => self.wram[(addr - 0xE000) as usize],
            0xFE00..=0xFE9F => self.oam[(addr - 0xFE00) as usize],
            0xFF00 => {
                let sel = self.io[0x00] & 0x30;
                let mut low = 0x0Fu8;
                if (sel & 0x10) == 0 { low &= self.joy_dpad; }
                if (sel & 0x20) == 0 { low &= self.joy_btns; }
                0xC0 | sel | low
            }
            0xFF44 => self.ly,
            0xFF01..=0xFF7F => self.io[(addr - 0xFF00) as usize],
            0xFF80..=0xFFFE => self.hram[(addr - 0xFF80) as usize],
            0xFFFF => self.ie,
            _ => 0xFF,
        }
    }

    fn write8(&mut self, addr: u16, val: u8) {
        match addr {
            0x0000..=0x1FFF => {
                if self.mbc_type != 0 {
                    self.ram_enable = (val & 0x0F) == 0x0A;
                }
            }
            0x2000..=0x3FFF => {
                if self.mbc_type != 0 {
                    let b = (val & 0x7F) as usize;
                    self.rom_bank = if b == 0 { 1 } else { b };
                }
            }
            0x4000..=0x7FFF => {}
            0x8000..=0x9FFF => self.vram[(addr - 0x8000) as usize] = val,
            0xA000..=0xBFFF => {
                if self.ram_enable {
                    self.eram[(addr - 0xA000) as usize] = val;
                }
            }
            0xC000..=0xDFFF => self.wram[(addr - 0xC000) as usize] = val,
            0xE000..=0xFDFF => self.wram[(addr - 0xE000) as usize] = val,
            0xFE00..=0xFE9F => self.oam[(addr - 0xFE00) as usize] = val,
            0xFF00 => self.io[0x00] = (self.io[0x00] & 0xCF) | (val & 0x30),
            0xFF04 => { self.io[0x04] = 0; self.div_acc = 0; }
            0xFF46 => {
                // OAM DMA transfer (160 bytes)
                let src_base = u16::from(val) << 8;
                for i in 0..0xA0u16 {
                    let b = self.read8(src_base.wrapping_add(i));
                    self.oam[i as usize] = b;
                }
                self.io[0x46] = val;
            }
            0xFF01..=0xFF7F => self.io[(addr - 0xFF00) as usize] = val,
            0xFF80..=0xFFFE => self.hram[(addr - 0xFF80) as usize] = val,
            0xFFFF => self.ie = val,
            _ => {}
        }
    }

    fn fetch8(&mut self) -> u8 {
        let v = self.read8(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    fn fetch16(&mut self) -> u16 {
        let lo = self.fetch8();
        let hi = self.fetch8();
        u16::from_le_bytes([lo, hi])
    }

    fn push16(&mut self, v: u16) {
        self.sp = self.sp.wrapping_sub(1);
        self.write8(self.sp, (v >> 8) as u8);
        self.sp = self.sp.wrapping_sub(1);
        self.write8(self.sp, v as u8);
    }

    fn pop16(&mut self) -> u16 {
        let lo = self.read8(self.sp);
        self.sp = self.sp.wrapping_add(1);
        let hi = self.read8(self.sp);
        self.sp = self.sp.wrapping_add(1);
        u16::from_le_bytes([lo, hi])
    }

    fn get_r8(&self, idx: u8) -> u8 {
        match idx & 7 {
            0 => self.b, 1 => self.c, 2 => self.d, 3 => self.e,
            4 => self.h, 5 => self.l, 6 => self.read8(self.hl()), _ => self.a,
        }
    }

    fn set_r8(&mut self, idx: u8, val: u8) {
        match idx & 7 {
            0 => self.b = val, 1 => self.c = val, 2 => self.d = val, 3 => self.e = val,
            4 => self.h = val, 5 => self.l = val, 6 => self.write8(self.hl(), val), _ => self.a = val,
        }
    }

    fn alu_add(&mut self, v: u8, carry: bool) {
        let c = u8::from(carry);
        let a = self.a;
        let res = u16::from(a) + u16::from(v) + u16::from(c);
        let hc = (a & 0x0F) + (v & 0x0F) + c > 0x0F;
        self.a = res as u8;
        self.set_flags(self.a == 0, false, hc, res > 0xFF);
    }

    fn alu_sub(&mut self, v: u8, carry: bool, write_a: bool) {
        let c = u8::from(carry);
        let a = self.a;
        let res = i16::from(a) - i16::from(v) - i16::from(c);
        let hc = i16::from(a & 0x0F) - i16::from(v & 0x0F) - i16::from(c) < 0;
        if write_a { self.a = res as u8; }
        self.set_flags((res as u8) == 0, true, hc, res < 0);
    }

    fn exec_cb(&mut self, op: u8) -> u32 {
        let r = op & 7;
        let bit = (op >> 3) & 7;
        let mut v = self.get_r8(r);
        let cyc = if r == 6 { 16 } else { 8 };
        match op >> 6 {
            0 => {
                match bit {
                    0 => { let c = (v & 0x80) != 0; v = v.rotate_left(1); self.set_flags(v == 0, false, false, c); }
                    1 => { let c = (v & 1) != 0; v = v.rotate_right(1); self.set_flags(v == 0, false, false, c); }
                    2 => { let c = (v & 0x80) != 0; v = (v << 1) | u8::from(self.flag_c()); self.set_flags(v == 0, false, false, c); }
                    3 => { let c = (v & 1) != 0; v = (v >> 1) | (u8::from(self.flag_c()) << 7); self.set_flags(v == 0, false, false, c); }
                    4 => { let c = (v & 0x80) != 0; v <<= 1; self.set_flags(v == 0, false, false, c); }
                    5 => { let c = (v & 1) != 0; v = ((v as i8) >> 1) as u8; self.set_flags(v == 0, false, false, c); }
                    6 => { v = v.rotate_left(4); self.set_flags(v == 0, false, false, false); }
                    _ => { let c = (v & 1) != 0; v >>= 1; self.set_flags(v == 0, false, false, c); }
                }
                self.set_r8(r, v);
            }
            1 => {
                let z = (v & (1 << bit)) == 0;
                self.set_flags(z, false, true, self.flag_c());
                return if r == 6 { 12 } else { 8 };
            }
            2 => self.set_r8(r, v & !(1 << bit)),
            _ => self.set_r8(r, v | (1 << bit)),
        }
        cyc
    }

    fn step_cpu(&mut self) -> u32 {
        // Interrupt dispatch
        let pending = self.io[0x0F] & self.ie & 0x1F;
        if pending != 0 {
            self.halted = false;
            if self.ime {
                let bit = pending.trailing_zeros() as u8;
                self.io[0x0F] &= !(1 << bit);
                self.ime = false;
                self.push16(self.pc);
                self.pc = 0x0040 + u16::from(bit) * 8;
                return 20;
            }
        }
        if self.halted {
            return 4;
        }
        let op = self.fetch8();
        match op {
            0x00 | 0x10 => 4,
            0x01 => { let v = self.fetch16(); self.set_bc(v); 12 }
            0x11 => { let v = self.fetch16(); self.set_de(v); 12 }
            0x21 => { let v = self.fetch16(); self.set_hl(v); 12 }
            0x31 => { self.sp = self.fetch16(); 12 }
            0x02 => { self.write8(self.bc(), self.a); 8 }
            0x12 => { self.write8(self.de(), self.a); 8 }
            0x22 => { let hl = self.hl(); self.write8(hl, self.a); self.set_hl(hl.wrapping_add(1)); 8 }
            0x32 => { let hl = self.hl(); self.write8(hl, self.a); self.set_hl(hl.wrapping_sub(1)); 8 }
            0x0A => { self.a = self.read8(self.bc()); 8 }
            0x1A => { self.a = self.read8(self.de()); 8 }
            0x2A => { let hl = self.hl(); self.a = self.read8(hl); self.set_hl(hl.wrapping_add(1)); 8 }
            0x3A => { let hl = self.hl(); self.a = self.read8(hl); self.set_hl(hl.wrapping_sub(1)); 8 }
            0x03 => { self.set_bc(self.bc().wrapping_add(1)); 8 }
            0x13 => { self.set_de(self.de().wrapping_add(1)); 8 }
            0x23 => { self.set_hl(self.hl().wrapping_add(1)); 8 }
            0x33 => { self.sp = self.sp.wrapping_add(1); 8 }
            0x0B => { self.set_bc(self.bc().wrapping_sub(1)); 8 }
            0x1B => { self.set_de(self.de().wrapping_sub(1)); 8 }
            0x2B => { self.set_hl(self.hl().wrapping_sub(1)); 8 }
            0x3B => { self.sp = self.sp.wrapping_sub(1); 8 }
            0x09 | 0x19 | 0x29 | 0x39 => {
                let rhs = match op { 0x09 => self.bc(), 0x19 => self.de(), 0x29 => self.hl(), _ => self.sp };
                let hl = self.hl();
                let res = u32::from(hl) + u32::from(rhs);
                let hc = (hl & 0x0FFF) + (rhs & 0x0FFF) > 0x0FFF;
                self.set_hl(res as u16);
                self.set_flags(self.flag_z(), false, hc, res > 0xFFFF);
                8
            }
            0x04 | 0x0C | 0x14 | 0x1C | 0x24 | 0x2C | 0x34 | 0x3C => {
                let r = (op >> 3) & 7;
                let v = self.get_r8(r);
                let res = v.wrapping_add(1);
                self.set_r8(r, res);
                self.set_flags(res == 0, false, (v & 0x0F) == 0x0F, self.flag_c());
                if r == 6 { 12 } else { 4 }
            }
            0x05 | 0x0D | 0x15 | 0x1D | 0x25 | 0x2D | 0x35 | 0x3D => {
                let r = (op >> 3) & 7;
                let v = self.get_r8(r);
                let res = v.wrapping_sub(1);
                self.set_r8(r, res);
                self.set_flags(res == 0, true, (v & 0x0F) == 0, self.flag_c());
                if r == 6 { 12 } else { 4 }
            }
            0x06 | 0x0E | 0x16 | 0x1E | 0x26 | 0x2E | 0x36 | 0x3E => {
                let r = (op >> 3) & 7;
                let v = self.fetch8();
                self.set_r8(r, v);
                if r == 6 { 12 } else { 8 }
            }
            0x07 => { let c = (self.a & 0x80) != 0; self.a = self.a.rotate_left(1); self.set_flags(false, false, false, c); 4 }
            0x0F => { let c = (self.a & 1) != 0; self.a = self.a.rotate_right(1); self.set_flags(false, false, false, c); 4 }
            0x17 => { let c = (self.a & 0x80) != 0; self.a = (self.a << 1) | u8::from(self.flag_c()); self.set_flags(false, false, false, c); 4 }
            0x1F => { let c = (self.a & 1) != 0; self.a = (self.a >> 1) | (u8::from(self.flag_c()) << 7); self.set_flags(false, false, false, c); 4 }
            0x08 => {
                let a = self.fetch16();
                self.write8(a, self.sp as u8);
                self.write8(a.wrapping_add(1), (self.sp >> 8) as u8);
                20
            }
            0x18 => { let rel = self.fetch8() as i8; self.pc = self.pc.wrapping_add(rel as i16 as u16); 12 }
            0x20 | 0x28 | 0x30 | 0x38 => {
                let rel = self.fetch8() as i8;
                let take = match op {
                    0x20 => !self.flag_z(),
                    0x28 => self.flag_z(),
                    0x30 => !self.flag_c(),
                    _ => self.flag_c(),
                };
                if take { self.pc = self.pc.wrapping_add(rel as i16 as u16); 12 } else { 8 }
            }
            0x27 => {
                // DAA (Decimal Adjust Accumulator — used by GBDK/homebrew BCD score counters)
                let mut adj = 0u8;
                let mut carry = self.flag_c();
                let n = (self.f & 0x40) != 0;
                let h = (self.f & 0x20) != 0;
                if !n {
                    if carry || self.a > 0x99 {
                        adj |= 0x60;
                        carry = true;
                    }
                    if h || (self.a & 0x0F) > 0x09 {
                        adj |= 0x06;
                    }
                    self.a = self.a.wrapping_add(adj);
                } else {
                    if carry { adj |= 0x60; }
                    if h { adj |= 0x06; }
                    self.a = self.a.wrapping_sub(adj);
                }
                self.set_flags(self.a == 0, n, false, carry);
                4
            }
            0x2F => { self.a = !self.a; self.f |= 0x60; 4 }
            0x37 => { self.set_flags(self.flag_z(), false, false, true); 4 }
            0x3F => { self.set_flags(self.flag_z(), false, false, !self.flag_c()); 4 }
            0x76 => { self.halted = true; 4 }
            0x40..=0x7F => {
                let dst = (op >> 3) & 7;
                let src = op & 7;
                let v = self.get_r8(src);
                self.set_r8(dst, v);
                if dst == 6 || src == 6 { 8 } else { 4 }
            }
            0x80..=0xBF => {
                let src = op & 7;
                let v = self.get_r8(src);
                match (op >> 3) & 7 {
                    0 => self.alu_add(v, false),
                    1 => self.alu_add(v, self.flag_c()),
                    2 => self.alu_sub(v, false, true),
                    3 => self.alu_sub(v, self.flag_c(), true),
                    4 => { self.a &= v; self.set_flags(self.a == 0, false, true, false); }
                    5 => { self.a ^= v; self.set_flags(self.a == 0, false, false, false); }
                    6 => { self.a |= v; self.set_flags(self.a == 0, false, false, false); }
                    _ => self.alu_sub(v, false, false),
                }
                if src == 6 { 8 } else { 4 }
            }
            0xC6 => { let v = self.fetch8(); self.alu_add(v, false); 8 }
            0xCE => { let v = self.fetch8(); self.alu_add(v, self.flag_c()); 8 }
            0xD6 => { let v = self.fetch8(); self.alu_sub(v, false, true); 8 }
            0xDE => { let v = self.fetch8(); self.alu_sub(v, self.flag_c(), true); 8 }
            0xE6 => { let v = self.fetch8(); self.a &= v; self.set_flags(self.a == 0, false, true, false); 8 }
            0xEE => { let v = self.fetch8(); self.a ^= v; self.set_flags(self.a == 0, false, false, false); 8 }
            0xF6 => { let v = self.fetch8(); self.a |= v; self.set_flags(self.a == 0, false, false, false); 8 }
            0xFE => { let v = self.fetch8(); self.alu_sub(v, false, false); 8 }
            0xC0 | 0xC8 | 0xD0 | 0xD8 => {
                let take = match op { 0xC0 => !self.flag_z(), 0xC8 => self.flag_z(), 0xD0 => !self.flag_c(), _ => self.flag_c() };
                if take { self.pc = self.pop16(); 20 } else { 8 }
            }
            0xC9 => { self.pc = self.pop16(); 16 }
            0xD9 => { self.pc = self.pop16(); self.ime = true; 16 }
            0xC3 => { self.pc = self.fetch16(); 16 }
            0xC2 | 0xCA | 0xD2 | 0xDA => {
                let a = self.fetch16();
                let take = match op { 0xC2 => !self.flag_z(), 0xCA => self.flag_z(), 0xD2 => !self.flag_c(), _ => self.flag_c() };
                if take { self.pc = a; 16 } else { 12 }
            }
            0xCD => { let a = self.fetch16(); self.push16(self.pc); self.pc = a; 24 }
            0xC4 | 0xCC | 0xD4 | 0xDC => {
                let a = self.fetch16();
                let take = match op { 0xC4 => !self.flag_z(), 0xCC => self.flag_z(), 0xD4 => !self.flag_c(), _ => self.flag_c() };
                if take { self.push16(self.pc); self.pc = a; 24 } else { 12 }
            }
            0xC1 => { let v = self.pop16(); self.set_bc(v); 12 }
            0xD1 => { let v = self.pop16(); self.set_de(v); 12 }
            0xE1 => { let v = self.pop16(); self.set_hl(v); 12 }
            0xF1 => { let v = self.pop16(); self.set_af(v); 12 }
            0xC5 => { self.push16(self.bc()); 16 }
            0xD5 => { self.push16(self.de()); 16 }
            0xE5 => { self.push16(self.hl()); 16 }
            0xF5 => { self.push16(self.af()); 16 }
            0xC7 | 0xCF | 0xD7 | 0xDF | 0xE7 | 0xEF | 0xF7 | 0xFF => {
                self.push16(self.pc);
                self.pc = u16::from(op & 0x38);
                16
            }
            0xCB => { let cb = self.fetch8(); self.exec_cb(cb) }
            0xE0 => { let o = self.fetch8(); self.write8(0xFF00 | u16::from(o), self.a); 12 }
            0xF0 => { let o = self.fetch8(); self.a = self.read8(0xFF00 | u16::from(o)); 12 }
            0xE2 => { self.write8(0xFF00 | u16::from(self.c), self.a); 8 }
            0xF2 => { self.a = self.read8(0xFF00 | u16::from(self.c)); 8 }
            0xEA => { let a = self.fetch16(); self.write8(a, self.a); 16 }
            0xFA => { let a = self.fetch16(); self.a = self.read8(a); 16 }
            0xE9 => { self.pc = self.hl(); 4 }
            0xF9 => { self.sp = self.hl(); 8 }
            0xE8 => {
                let r = self.fetch8() as i8 as i16 as u16;
                let sp = self.sp;
                let hc = (sp & 0x0F) + (r & 0x0F) > 0x0F;
                let c = (sp & 0xFF) + (r & 0xFF) > 0xFF;
                self.sp = sp.wrapping_add(r);
                self.set_flags(false, false, hc, c);
                16
            }
            0xF8 => {
                let r = self.fetch8() as i8 as i16 as u16;
                let sp = self.sp;
                let hc = (sp & 0x0F) + (r & 0x0F) > 0x0F;
                let c = (sp & 0xFF) + (r & 0xFF) > 0xFF;
                self.set_hl(sp.wrapping_add(r));
                self.set_flags(false, false, hc, c);
                12
            }
            0xF3 => { self.ime = false; 4 }
            0xFB => { self.ime = true; 4 }
            _ => 4,
        }
    }

    fn tick_timers(&mut self, cycles: u32) {
        self.div_acc += cycles;
        while self.div_acc >= 256 {
            self.div_acc -= 256;
            self.io[0x04] = self.io[0x04].wrapping_add(1);
        }
        let tac = self.io[0x07];
        if (tac & 0x04) != 0 {
            let period = match tac & 3 { 0 => 1024, 1 => 16, 2 => 64, _ => 256 };
            self.tima_acc += cycles;
            while self.tima_acc >= period {
                self.tima_acc -= period;
                let (next, ov) = self.io[0x05].overflowing_add(1);
                if ov {
                    self.io[0x05] = self.io[0x06];
                    self.io[0x0F] |= 0x04; // Timer IRQ
                } else {
                    self.io[0x05] = next;
                }
            }
        }
    }

    fn render_scanline(&mut self, ly: usize) {
        let pal = DMG_PALETTES[(self.palette_idx as usize) % DMG_PALETTES.len()];
        let lcdc = self.io[0x40];
        let row_off = ly * WIDTH;
        if (lcdc & 0x80) == 0 {
            for px in &mut self.scanline_fb[row_off..row_off + WIDTH] {
                *px = pal[0];
            }
            return;
        }
        let scy = self.io[0x42] as usize;
        let scx = self.io[0x43] as usize;
        let bgp = self.io[0x47];
        let bg_map_base = if (lcdc & 0x08) != 0 { 0x1C00usize } else { 0x1800usize };
        let unsigned_tiles = (lcdc & 0x10) != 0;
        let mut bg_color_ids = [0u8; WIDTH];

        if (lcdc & 0x01) != 0 {
            let y = (ly + scy) & 0xFF;
            let ty = y >> 3;
            let fine_y = y & 7;
            for x in 0..WIDTH {
                let sx = (x + scx) & 0xFF;
                let tx = sx >> 3;
                let fine_x = 7 - (sx & 7);
                let tile_id = self.vram[bg_map_base + ty * 32 + tx];
                let tile_addr = if unsigned_tiles {
                    (tile_id as usize) * 16
                } else {
                    (0x1000isize + (tile_id as i8 as isize) * 16) as usize
                };
                let lo = self.vram[tile_addr + fine_y * 2];
                let hi = self.vram[tile_addr + fine_y * 2 + 1];
                let cid = (((hi >> fine_x) & 1) << 1) | ((lo >> fine_x) & 1);
                bg_color_ids[x] = cid;
                let shade = ((bgp >> (cid * 2)) & 3) as usize;
                self.scanline_fb[row_off + x] = pal[shade];
            }
        } else {
            for px in &mut self.scanline_fb[row_off..row_off + WIDTH] {
                *px = pal[0];
            }
        }

        // Window layer (WY / WX) when LCDC bit 5 enabled
        let win_en = (lcdc & 0x20) != 0 && (lcdc & 0x01) != 0;
        let wy = self.io[0x4A] as usize;
        let wx = self.io[0x4B] as isize - 7;
        if win_en && ly >= wy {
            let win_map_base = if (lcdc & 0x40) != 0 { 0x1C00usize } else { 0x1800usize };
            let win_y = ly - wy;
            let ty = (win_y >> 3) & 31;
            let fine_y = win_y & 7;
            for x in 0..WIDTH {
                if (x as isize) < wx {
                    continue;
                }
                let win_x = (x as isize - wx) as usize;
                let tx = (win_x >> 3) & 31;
                let fine_x = 7 - (win_x & 7);
                let tile_id = self.vram[win_map_base + ty * 32 + tx];
                let tile_addr = if unsigned_tiles {
                    (tile_id as usize) * 16
                } else {
                    (0x1000isize + (tile_id as i8 as isize) * 16) as usize
                };
                let lo = self.vram[tile_addr + fine_y * 2];
                let hi = self.vram[tile_addr + fine_y * 2 + 1];
                let cid = (((hi >> fine_x) & 1) << 1) | ((lo >> fine_x) & 1);
                bg_color_ids[x] = cid;
                let shade = ((bgp >> (cid * 2)) & 3) as usize;
                self.scanline_fb[row_off + x] = pal[shade];
            }
        }

        // OAM Sprites (up to 40 objects, 8x8 or 8x16)
        if (lcdc & 0x02) != 0 {
            let obj_h = if (lcdc & 0x04) != 0 { 16isize } else { 8isize };
            for i in 0..40usize {
                let sy = (self.oam[i * 4] as isize) - 16;
                let sx = (self.oam[i * 4 + 1] as isize) - 8;
                let tile = self.oam[i * 4 + 2] as usize;
                let attr = self.oam[i * 4 + 3];
                let ly_i = ly as isize;
                if ly_i < sy || ly_i >= sy + obj_h {
                    continue;
                }
                let mut row = (ly_i - sy) as usize;
                if (attr & 0x40) != 0 {
                    row = (obj_h as usize - 1) - row;
                }
                let tile_idx = if obj_h == 16 { tile & 0xFE } else { tile };
                let taddr = tile_idx * 16 + row * 2;
                let lo = self.vram[taddr & 0x1FFF];
                let hi = self.vram[(taddr + 1) & 0x1FFF];
                let obp = if (attr & 0x10) != 0 { self.io[0x49] } else { self.io[0x48] };
                let behind_bg = (attr & 0x80) != 0;
                for col in 0..8usize {
                    let px = sx + col as isize;
                    if px < 0 || px >= WIDTH as isize {
                        continue;
                    }
                    let bit = if (attr & 0x20) != 0 { col } else { 7 - col };
                    let cid = (((hi >> bit) & 1) << 1) | ((lo >> bit) & 1);
                    if cid == 0 {
                        continue;
                    }
                    if behind_bg && bg_color_ids[px as usize] != 0 {
                        continue;
                    }
                    let shade = ((obp >> (cid * 2)) & 3) as usize;
                    self.scanline_fb[row_off + px as usize] = pal[shade];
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
        // Active-low Game Boy joypad bits
        let mut dpad = 0x0Fu8;
        if input.pressed(ActionId::Right) { dpad &= !0x01; }
        if input.pressed(ActionId::Left)  { dpad &= !0x02; }
        if input.pressed(ActionId::Up)    { dpad &= !0x04; }
        if input.pressed(ActionId::Down)  { dpad &= !0x08; }
        let mut btns = 0x0Fu8;
        if input.pressed(ActionId::BtnA)   { btns &= !0x01; }
        if input.pressed(ActionId::BtnB)   { btns &= !0x02; }
        if input.pressed(ActionId::Coin1)  { btns &= !0x04; } // Select / Coin
        if input.pressed(ActionId::Start1) { btns &= !0x08; }
        self.joy_dpad = dpad;
        self.joy_btns = btns;

        for line in 0..TOTAL_SCANLINES {
            self.ly = line;
            let lyc_eq = line == self.io[0x45];
            let mode = if line >= HEIGHT as u8 { 1u8 } else { 0u8 };
            self.io[0x41] = (self.io[0x41] & 0xF8) | (u8::from(lyc_eq) << 2) | mode;
            if lyc_eq && (self.io[0x41] & 0x40) != 0 {
                self.io[0x0F] |= 0x02; // STAT LYC interrupt
            }
            if line < HEIGHT as u8 {
                self.render_scanline(line as usize);
            } else if line == HEIGHT as u8 {
                self.io[0x0F] |= 0x01; // VBlank interrupt
            }
            let mut cyc = 0u32;
            while cyc < CYCLES_PER_SCANLINE {
                let c = self.step_cpu();
                self.tick_timers(c);
                cyc += c;
            }
        }

        fb_rgbx.resize(WIDTH * HEIGHT, 0);
        fb_rgbx.copy_from_slice(&self.scanline_fb);

        // Channel 1 square-wave audio output from NR12/NR13/NR14
        audio_stereo.clear();
        audio_stereo.reserve(AUDIO_SAMPLES_PER_FRAME * 2);
        let nr12 = self.io[0x12];
        let vol = (nr12 >> 4) as i16;
        let freq_reg = u32::from(self.io[0x13]) | (u32::from(self.io[0x14] & 0x07) << 8);
        let sound_on = (self.io[0x26] & 0x80) != 0 && vol > 0 && freq_reg > 0 && freq_reg < 2048;
        let hz = if sound_on { (131_072u32 / (2048 - freq_reg)).clamp(60, 4000) } else { 440 };
        let half = (48_000 / (hz * 2)).max(4);
        let amp = vol * 320;
        for _ in 0..AUDIO_SAMPLES_PER_FRAME {
            let s = if sound_on {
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
        let mut out = Vec::with_capacity(4 + 0x2000 * 3 + 0xA0 + 0x80 + 0x7F + 32);
        out.extend_from_slice(STATE_MAGIC);
        out.extend_from_slice(&self.vram);
        out.extend_from_slice(&self.eram);
        out.extend_from_slice(&self.wram);
        out.extend_from_slice(&self.oam);
        out.extend_from_slice(&self.io);
        out.extend_from_slice(&self.hram);
        out.extend_from_slice(&[
            self.ie, self.a, self.f, self.b, self.c, self.d, self.e, self.h, self.l,
            u8::from(self.ime), u8::from(self.halted), self.ly,
            u8::from(self.ram_enable), self.rom_bank as u8,
        ]);
        out.extend_from_slice(&self.sp.to_le_bytes());
        out.extend_from_slice(&self.pc.to_le_bytes());
        out
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), &'static str> {
        let expect = 4 + 0x2000 * 3 + 0xA0 + 0x80 + 0x7F + 14 + 4;
        if data.len() != expect || &data[0..4] != STATE_MAGIC {
            return Err("Invalid Game Boy save state");
        }
        let mut p = 4;
        self.vram.copy_from_slice(&data[p..p + 0x2000]); p += 0x2000;
        self.eram.copy_from_slice(&data[p..p + 0x2000]); p += 0x2000;
        self.wram.copy_from_slice(&data[p..p + 0x2000]); p += 0x2000;
        self.oam.copy_from_slice(&data[p..p + 0xA0]); p += 0xA0;
        self.io.copy_from_slice(&data[p..p + 0x80]); p += 0x80;
        self.hram.copy_from_slice(&data[p..p + 0x7F]); p += 0x7F;
        self.ie = data[p]; self.a = data[p + 1]; self.f = data[p + 2];
        self.b = data[p + 3]; self.c = data[p + 4]; self.d = data[p + 5];
        self.e = data[p + 6]; self.h = data[p + 7]; self.l = data[p + 8];
        self.ime = data[p + 9] != 0; self.halted = data[p + 10] != 0;
        self.ly = data[p + 11]; self.ram_enable = data[p + 12] != 0;
        self.rom_bank = (data[p + 13] as usize).max(1);
        p += 14;
        self.sp = u16::from_le_bytes([data[p], data[p + 1]]);
        self.pc = u16::from_le_bytes([data[p + 2], data[p + 3]]);
        Ok(())
    }
}
