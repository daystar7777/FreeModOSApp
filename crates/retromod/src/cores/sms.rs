//! Real Sega Master System / Game Gear Core (Zilog Z80 CPU + Mode-4 VDP + SN76489 PSG).
//! 100% original MIT, freestanding `no_std + alloc`.

use alloc::{vec, vec::Vec};

use crate::cores::{CoreFault, CoreInput, AUDIO_SAMPLES_PER_FRAME};
use crate::input::ActionId;

pub const WIDTH: usize = 256;
pub const HEIGHT: usize = 192;
const CYCLES_PER_FRAME: u32 = 59_736; // 3.58 MHz / 60 Hz
const STATE_MAGIC: &[u8; 4] = b"SMST";

pub struct SmsCore {
    rom: Vec<u8>,
    ram: Vec<u8>,
    vram: Vec<u8>,
    cram: [u8; 32],
    vdp_regs: [u8; 16],
    vdp_addr: u16,
    vdp_code: u8,
    vdp_latch: bool,
    vdp_read_buf: u8,
    vdp_status: u8,
    banks: [usize; 3],

    // Z80 CPU state
    a: u8,
    f: u8,
    b: u8,
    c: u8,
    d: u8,
    e: u8,
    h: u8,
    l: u8,
    ix: u16,
    iy: u16,
    sp: u16,
    pc: u16,
    iff1: bool,
    halted: bool,

    // Joypad & SN76489 PSG tone 0
    port_dc: u8,
    port_dd: u8,
    psg_latch_ch: u8,
    psg_latch_vol: bool,
    psg_tone0: u16,
    psg_vol0: u8,
    audio_phase: u32,
}

impl SmsCore {
    pub fn new(rom: &[u8]) -> Result<Self, CoreFault> {
        if rom.len() < 16 {
            return Err(CoreFault::InvalidRom("SMS/GG ROM is too small"));
        }
        let mut padded = rom.to_vec();
        if padded.len() < 0x8000 {
            padded.resize(0x8000, 0xFF);
        }
        let mut core = Self {
            rom: padded,
            ram: vec![0; 0x2000],
            vram: vec![0; 0x4000],
            cram: [0; 32],
            vdp_regs: [0; 16],
            vdp_addr: 0,
            vdp_code: 0,
            vdp_latch: false,
            vdp_read_buf: 0,
            vdp_status: 0,
            banks: [0, 1, 2],
            a: 0, f: 0, b: 0, c: 0, d: 0, e: 0, h: 0, l: 0,
            ix: 0, iy: 0, sp: 0xDFF0, pc: 0x0000,
            iff1: false, halted: false,
            port_dc: 0xFF, port_dd: 0xFF,
            psg_latch_ch: 0, psg_latch_vol: false,
            psg_tone0: 0, psg_vol0: 0x0F,
            audio_phase: 0,
        };
        core.reset();
        Ok(core)
    }

    pub fn reset(&mut self) {
        self.ram.fill(0);
        self.vram.fill(0);
        self.cram = [0; 32];
        self.vdp_regs = [0; 16];
        self.vdp_regs[0] = 0x04; // Mode 4
        self.vdp_regs[1] = 0xE0; // Display + VBlank IRQ enabled
        self.vdp_regs[2] = 0x0E; // Nametable @ 0x3800
        self.vdp_regs[5] = 0x7E; // SAT @ 0x3F00
        self.vdp_addr = 0; self.vdp_code = 0; self.vdp_latch = false;
        self.vdp_status = 0;
        self.banks = [0, 1, 2];
        self.a = 0; self.f = 0; self.b = 0; self.c = 0;
        self.d = 0; self.e = 0; self.h = 0; self.l = 0;
        self.ix = 0; self.iy = 0; self.sp = 0xDFF0; self.pc = 0x0000;
        self.iff1 = false; self.halted = false;
        self.psg_tone0 = 0; self.psg_vol0 = 0x0F;
    }

    #[inline] fn bc(&self) -> u16 { (u16::from(self.b) << 8) | u16::from(self.c) }
    #[inline] fn de(&self) -> u16 { (u16::from(self.d) << 8) | u16::from(self.e) }
    #[inline] fn hl(&self) -> u16 { (u16::from(self.h) << 8) | u16::from(self.l) }
    #[inline] fn set_bc(&mut self, v: u16) { self.b = (v >> 8) as u8; self.c = v as u8; }
    #[inline] fn set_de(&mut self, v: u16) { self.d = (v >> 8) as u8; self.e = v as u8; }
    #[inline] fn set_hl(&mut self, v: u16) { self.h = (v >> 8) as u8; self.l = v as u8; }
    #[inline] fn flag_z(&self) -> bool { (self.f & 0x40) != 0 }
    #[inline] fn flag_c(&self) -> bool { (self.f & 0x01) != 0 }
    #[inline] fn set_sz(&mut self, v: u8, c: bool) {
        self.f = (v & 0x80) | (if v == 0 { 0x40 } else { 0 }) | u8::from(c);
    }

    fn read8(&self, addr: u16) -> u8 {
        let bank_cnt = (self.rom.len() / 0x4000).max(1);
        match addr {
            0x0000..=0x03FF => self.rom.get(addr as usize).copied().unwrap_or(0xFF),
            0x0400..=0x3FFF => {
                let off = (self.banks[0] % bank_cnt) * 0x4000 + addr as usize;
                self.rom.get(off).copied().unwrap_or(0xFF)
            }
            0x4000..=0x7FFF => {
                let off = (self.banks[1] % bank_cnt) * 0x4000 + (addr as usize - 0x4000);
                self.rom.get(off).copied().unwrap_or(0xFF)
            }
            0x8000..=0xBFFF => {
                let off = (self.banks[2] % bank_cnt) * 0x4000 + (addr as usize - 0x8000);
                self.rom.get(off).copied().unwrap_or(0xFF)
            }
            0xC000..=0xFFFF => self.ram[(addr as usize) & 0x1FFF],
        }
    }

    fn write8(&mut self, addr: u16, val: u8) {
        if addr >= 0xC000 {
            self.ram[(addr as usize) & 0x1FFF] = val;
            match addr {
                0xFFFD => self.banks[0] = val as usize,
                0xFFFE => self.banks[1] = val as usize,
                0xFFFF => self.banks[2] = val as usize,
                _ => {}
            }
        }
    }

    fn io_in(&mut self, port: u8) -> u8 {
        match port {
            0xBE => {
                let v = self.vdp_read_buf;
                self.vdp_read_buf = self.vram[(self.vdp_addr as usize) & 0x3FFF];
                self.vdp_addr = self.vdp_addr.wrapping_add(1) & 0x3FFF;
                self.vdp_latch = false;
                v
            }
            0xBF => {
                let st = self.vdp_status;
                self.vdp_status &= !0x80;
                self.vdp_latch = false;
                st
            }
            0xDC | 0xC0 => self.port_dc,
            0xDD | 0xC1 => self.port_dd,
            _ => 0xFF,
        }
    }

    fn io_out(&mut self, port: u8, val: u8) {
        match port {
            0x7E | 0x7F => {
                // SN76489 PSG write
                if (val & 0x80) != 0 {
                    self.psg_latch_ch = (val >> 5) & 3;
                    self.psg_latch_vol = (val & 0x10) != 0;
                    if self.psg_latch_ch == 0 {
                        if self.psg_latch_vol {
                            self.psg_vol0 = val & 0x0F;
                        } else {
                            self.psg_tone0 = (self.psg_tone0 & 0x3F0) | u16::from(val & 0x0F);
                        }
                    }
                } else if self.psg_latch_ch == 0 && !self.psg_latch_vol {
                    self.psg_tone0 = (self.psg_tone0 & 0x00F) | (u16::from(val & 0x3F) << 4);
                }
            }
            0xBE => {
                if self.vdp_code == 3 {
                    self.cram[(self.vdp_addr as usize) & 0x1F] = val;
                } else {
                    self.vram[(self.vdp_addr as usize) & 0x3FFF] = val;
                }
                self.vdp_addr = self.vdp_addr.wrapping_add(1) & 0x3FFF;
                self.vdp_latch = false;
            }
            0xBF => {
                if !self.vdp_latch {
                    self.vdp_addr = (self.vdp_addr & 0x3F00) | u16::from(val);
                    self.vdp_latch = true;
                } else {
                    self.vdp_addr = (self.vdp_addr & 0x00FF) | (u16::from(val & 0x3F) << 8);
                    self.vdp_code = (val >> 6) & 3;
                    self.vdp_latch = false;
                    if self.vdp_code == 2 {
                        let reg = (val & 0x0F) as usize;
                        self.vdp_regs[reg] = (self.vdp_addr & 0xFF) as u8;
                    } else if self.vdp_code == 0 {
                        self.vdp_read_buf = self.vram[(self.vdp_addr as usize) & 0x3FFF];
                        self.vdp_addr = self.vdp_addr.wrapping_add(1) & 0x3FFF;
                    }
                }
            }
            _ => {}
        }
    }

    fn fetch8(&mut self) -> u8 { let v = self.read8(self.pc); self.pc = self.pc.wrapping_add(1); v }
    fn fetch16(&mut self) -> u16 { let lo = self.fetch8(); let hi = self.fetch8(); u16::from_le_bytes([lo, hi]) }
    fn push16(&mut self, v: u16) {
        self.sp = self.sp.wrapping_sub(1); self.write8(self.sp, (v >> 8) as u8);
        self.sp = self.sp.wrapping_sub(1); self.write8(self.sp, v as u8);
    }
    fn pop16(&mut self) -> u16 {
        let lo = self.read8(self.sp); self.sp = self.sp.wrapping_add(1);
        let hi = self.read8(self.sp); self.sp = self.sp.wrapping_add(1);
        u16::from_le_bytes([lo, hi])
    }
    fn get_r(&self, idx: u8) -> u8 {
        match idx & 7 {
            0 => self.b, 1 => self.c, 2 => self.d, 3 => self.e,
            4 => self.h, 5 => self.l, 6 => self.read8(self.hl()), _ => self.a,
        }
    }
    fn set_r(&mut self, idx: u8, v: u8) {
        match idx & 7 {
            0 => self.b = v, 1 => self.c = v, 2 => self.d = v, 3 => self.e = v,
            4 => self.h = v, 5 => self.l = v, 6 => self.write8(self.hl(), v), _ => self.a = v,
        }
    }

    fn step_cpu(&mut self) -> u32 {
        if self.halted {
            return 4;
        }
        let op = self.fetch8();
        match op {
            0x00 => 4,
            0x01 => { let v = self.fetch16(); self.set_bc(v); 10 }
            0x11 => { let v = self.fetch16(); self.set_de(v); 10 }
            0x21 => { let v = self.fetch16(); self.set_hl(v); 10 }
            0x31 => { self.sp = self.fetch16(); 10 }
            0x02 => { self.write8(self.bc(), self.a); 7 }
            0x12 => { self.write8(self.de(), self.a); 7 }
            0x0A => { self.a = self.read8(self.bc()); 7 }
            0x1A => { self.a = self.read8(self.de()); 7 }
            0x32 => { let a = self.fetch16(); self.write8(a, self.a); 13 }
            0x3A => { let a = self.fetch16(); self.a = self.read8(a); 13 }
            0x03 => { self.set_bc(self.bc().wrapping_add(1)); 6 }
            0x13 => { self.set_de(self.de().wrapping_add(1)); 6 }
            0x23 => { self.set_hl(self.hl().wrapping_add(1)); 6 }
            0x33 => { self.sp = self.sp.wrapping_add(1); 6 }
            0x0B => { self.set_bc(self.bc().wrapping_sub(1)); 6 }
            0x1B => { self.set_de(self.de().wrapping_sub(1)); 6 }
            0x2B => { self.set_hl(self.hl().wrapping_sub(1)); 6 }
            0x3B => { self.sp = self.sp.wrapping_sub(1); 6 }
            0x04 | 0x0C | 0x14 | 0x1C | 0x24 | 0x2C | 0x34 | 0x3C => {
                let r = (op >> 3) & 7; let v = self.get_r(r).wrapping_add(1);
                self.set_r(r, v); self.set_sz(v, self.flag_c()); 4
            }
            0x05 | 0x0D | 0x15 | 0x1D | 0x25 | 0x2D | 0x35 | 0x3D => {
                let r = (op >> 3) & 7; let v = self.get_r(r).wrapping_sub(1);
                self.set_r(r, v); self.set_sz(v, self.flag_c()); 4
            }
            0x06 | 0x0E | 0x16 | 0x1E | 0x26 | 0x2E | 0x36 | 0x3E => {
                let r = (op >> 3) & 7; let v = self.fetch8(); self.set_r(r, v); 7
            }
            0x10 => {
                let rel = self.fetch8() as i8;
                self.b = self.b.wrapping_sub(1);
                if self.b != 0 { self.pc = self.pc.wrapping_add(rel as i16 as u16); 13 } else { 8 }
            }
            0x18 => { let rel = self.fetch8() as i8; self.pc = self.pc.wrapping_add(rel as i16 as u16); 12 }
            0x20 | 0x28 | 0x30 | 0x38 => {
                let rel = self.fetch8() as i8;
                let t = match op { 0x20 => !self.flag_z(), 0x28 => self.flag_z(), 0x30 => !self.flag_c(), _ => self.flag_c() };
                if t { self.pc = self.pc.wrapping_add(rel as i16 as u16); 12 } else { 7 }
            }
            0x76 => { self.halted = true; 4 }
            0x40..=0x7F => { let v = self.get_r(op & 7); self.set_r((op >> 3) & 7, v); 4 }
            0x80..=0xBF => {
                let v = self.get_r(op & 7);
                match (op >> 3) & 7 {
                    0 => { let (r, c) = self.a.overflowing_add(v); self.a = r; self.set_sz(r, c); }
                    2 => { let (r, c) = self.a.overflowing_sub(v); self.a = r; self.set_sz(r, c); }
                    4 => { self.a &= v; self.set_sz(self.a, false); }
                    5 => { self.a ^= v; self.set_sz(self.a, false); }
                    6 => { self.a |= v; self.set_sz(self.a, false); }
                    7 => { let (r, c) = self.a.overflowing_sub(v); self.set_sz(r, c); }
                    _ => {}
                }
                4
            }
            0xC6 => { let v = self.fetch8(); let (r, c) = self.a.overflowing_add(v); self.a = r; self.set_sz(r, c); 7 }
            0xD6 => { let v = self.fetch8(); let (r, c) = self.a.overflowing_sub(v); self.a = r; self.set_sz(r, c); 7 }
            0xE6 => { let v = self.fetch8(); self.a &= v; self.set_sz(self.a, false); 7 }
            0xEE => { let v = self.fetch8(); self.a ^= v; self.set_sz(self.a, false); 7 }
            0xF6 => { let v = self.fetch8(); self.a |= v; self.set_sz(self.a, false); 7 }
            0xFE => { let v = self.fetch8(); let (r, c) = self.a.overflowing_sub(v); self.set_sz(r, c); 7 }
            0xC3 => { self.pc = self.fetch16(); 10 }
            0xC2 | 0xCA | 0xD2 | 0xDA => {
                let a = self.fetch16();
                let t = match op { 0xC2 => !self.flag_z(), 0xCA => self.flag_z(), 0xD2 => !self.flag_c(), _ => self.flag_c() };
                if t { self.pc = a; } 10
            }
            0xCD => { let a = self.fetch16(); self.push16(self.pc); self.pc = a; 17 }
            0xC9 => { self.pc = self.pop16(); 10 }
            0xD3 => { let p = self.fetch8(); self.io_out(p, self.a); 11 }
            0xDB => { let p = self.fetch8(); self.a = self.io_in(p); 11 }
            0xC5 => { self.push16(self.bc()); 11 }
            0xD5 => { self.push16(self.de()); 11 }
            0xE5 => { self.push16(self.hl()); 11 }
            0xF5 => { self.push16((u16::from(self.a) << 8) | u16::from(self.f)); 11 }
            0xC1 => { let v = self.pop16(); self.set_bc(v); 10 }
            0xD1 => { let v = self.pop16(); self.set_de(v); 10 }
            0xE1 => { let v = self.pop16(); self.set_hl(v); 10 }
            0xF1 => { let v = self.pop16(); self.a = (v >> 8) as u8; self.f = v as u8; 10 }
            0xF3 => { self.iff1 = false; 4 }
            0xFB => { self.iff1 = true; 4 }
            0xCB => {
                let cb = self.fetch8();
                let r = cb & 7;
                let bit = (cb >> 3) & 7;
                let v = self.get_r(r);
                match cb >> 6 {
                    1 => self.set_sz(v & (1 << bit), self.flag_c()),
                    2 => self.set_r(r, v & !(1 << bit)),
                    3 => self.set_r(r, v | (1 << bit)),
                    _ => {}
                }
                8
            }
            0xED => {
                let ed = self.fetch8();
                match ed {
                    0xB0 => {
                        // LDIR
                        while self.bc() != 0 {
                            let v = self.read8(self.hl());
                            self.write8(self.de(), v);
                            self.set_hl(self.hl().wrapping_add(1));
                            self.set_de(self.de().wrapping_add(1));
                            self.set_bc(self.bc().wrapping_sub(1));
                        }
                        21
                    }
                    0xB3 => {
                        // OTIR (output B bytes from (HL) to port C)
                        loop {
                            let v = self.read8(self.hl());
                            self.set_hl(self.hl().wrapping_add(1));
                            self.io_out(self.c, v);
                            self.b = self.b.wrapping_sub(1);
                            if self.b == 0 { break; }
                        }
                        21
                    }
                    0x4D | 0x45 => { self.pc = self.pop16(); 14 }
                    _ => 8,
                }
            }
            _ => 4,
        }
    }

    #[inline]
    fn cram_rgb(entry: u8) -> u32 {
        let r = ((entry & 0x03) * 85) as u32;
        let g = (((entry >> 2) & 0x03) * 85) as u32;
        let b = (((entry >> 4) & 0x03) * 85) as u32;
        (r << 16) | (g << 8) | b
    }

    fn render_vdp(&self, fb_rgbx: &mut Vec<u32>) {
        fb_rgbx.resize(WIDTH * HEIGHT, 0);
        let bg_col = Self::cram_rgb(self.cram[16 + (self.vdp_regs[7] as usize & 0x0F)]);
        fb_rgbx.fill(bg_col);

        let nt_base = ((self.vdp_regs[2] as usize & 0x0E) << 10) & 0x3800;
        let scroll_x = self.vdp_regs[8] as usize;
        let scroll_y = self.vdp_regs[9] as usize;

        // Mode-4 4bpp background tiles (32x28 nametable)
        for py in 0..HEIGHT {
            let sy = (py + scroll_y) % 224;
            let ty = sy >> 3;
            let fine_y = sy & 7;
            for px in 0..WIDTH {
                let sx = px.wrapping_sub(scroll_x) & 0xFF;
                let tx = sx >> 3;
                let fine_x = sx & 7;
                let entry_addr = (nt_base + (ty * 32 + tx) * 2) & 0x3FFE;
                let entry = u16::from_le_bytes([self.vram[entry_addr], self.vram[entry_addr + 1]]);
                let tile = (entry & 0x1FF) as usize;
                let flip_h = (entry & 0x200) != 0;
                let flip_v = (entry & 0x400) != 0;
                let pal_off = if (entry & 0x800) != 0 { 16usize } else { 0usize };
                let r = if flip_v { 7 - fine_y } else { fine_y };
                let bit = if flip_h { fine_x } else { 7 - fine_x };
                let row_addr = (tile * 32 + r * 4) & 0x3FFC;
                let c0 = (self.vram[row_addr] >> bit) & 1;
                let c1 = (self.vram[row_addr + 1] >> bit) & 1;
                let c2 = (self.vram[row_addr + 2] >> bit) & 1;
                let c3 = (self.vram[row_addr + 3] >> bit) & 1;
                let cid = (c0 | (c1 << 1) | (c2 << 2) | (c3 << 3)) as usize;
                fb_rgbx[py * WIDTH + px] = Self::cram_rgb(self.cram[pal_off + cid]);
            }
        }

        // Mode-4 Sprites (SAT @ 0x3F00, up to 64 sprites)
        let sat = ((self.vdp_regs[5] as usize & 0x7E) << 7) & 0x3F00;
        let sp_base = if (self.vdp_regs[6] & 0x04) != 0 { 256usize } else { 0usize };
        for i in 0..64usize {
            let y_raw = self.vram[sat + i];
            if y_raw == 0xD0 {
                break;
            }
            let sy = (y_raw as usize) + 1;
            let sx = self.vram[sat + 0x80 + i * 2] as usize;
            let tile = sp_base + (self.vram[sat + 0x80 + i * 2 + 1] as usize);
            for row in 0..8usize {
                let py = sy + row;
                if py >= HEIGHT { continue; }
                let row_addr = (tile * 32 + row * 4) & 0x3FFC;
                for col in 0..8usize {
                    let px = sx + col;
                    if px >= WIDTH { continue; }
                    let bit = 7 - col;
                    let c0 = (self.vram[row_addr] >> bit) & 1;
                    let c1 = (self.vram[row_addr + 1] >> bit) & 1;
                    let c2 = (self.vram[row_addr + 2] >> bit) & 1;
                    let c3 = (self.vram[row_addr + 3] >> bit) & 1;
                    let cid = (c0 | (c1 << 1) | (c2 << 2) | (c3 << 3)) as usize;
                    if cid != 0 {
                        fb_rgbx[py * WIDTH + px] = Self::cram_rgb(self.cram[16 + cid]);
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
        let mut dc = 0xFFu8;
        if input.pressed(ActionId::Up)    { dc &= !0x01; }
        if input.pressed(ActionId::Down)  { dc &= !0x02; }
        if input.pressed(ActionId::Left)  { dc &= !0x04; }
        if input.pressed(ActionId::Right) { dc &= !0x08; }
        if input.pressed(ActionId::BtnA)  { dc &= !0x10; }
        if input.pressed(ActionId::BtnB)  { dc &= !0x20; }
        self.port_dc = dc;

        let mut cyc = 0u32;
        while cyc < CYCLES_PER_FRAME {
            cyc += self.step_cpu();
        }
        // Raise VBlank IRQ (IM1 vector 0x0038)
        self.vdp_status |= 0x80;
        if self.iff1 && (self.vdp_regs[1] & 0x20) != 0 {
            self.halted = false;
            self.iff1 = false;
            self.push16(self.pc);
            self.pc = 0x0038;
        }

        self.render_vdp(fb_rgbx);

        // SN76489 PSG Channel 0 square wave @ 48 kHz
        audio_stereo.clear();
        audio_stereo.reserve(AUDIO_SAMPLES_PER_FRAME * 2);
        let on = self.psg_vol0 < 0x0F && self.psg_tone0 > 0;
        let hz = if on { (3_579_545u32 / (32 * u32::from(self.psg_tone0))).clamp(60, 4500) } else { 440 };
        let half = (48_000 / (hz * 2)).max(4);
        let amp = i16::from(15 - (self.psg_vol0 & 0x0F)) * 300;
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
        let mut out = Vec::with_capacity(4 + 0x2000 + 0x4000 + 32 + 16 + 32);
        out.extend_from_slice(STATE_MAGIC);
        out.extend_from_slice(&self.ram);
        out.extend_from_slice(&self.vram);
        out.extend_from_slice(&self.cram);
        out.extend_from_slice(&self.vdp_regs);
        out.extend_from_slice(&[
            self.a, self.f, self.b, self.c, self.d, self.e, self.h, self.l,
            u8::from(self.iff1), u8::from(self.halted), self.vdp_code, u8::from(self.vdp_latch),
            self.vdp_status, self.psg_vol0, self.banks[0] as u8, self.banks[1] as u8, self.banks[2] as u8,
        ]);
        out.extend_from_slice(&self.sp.to_le_bytes());
        out.extend_from_slice(&self.pc.to_le_bytes());
        out.extend_from_slice(&self.vdp_addr.to_le_bytes());
        out.extend_from_slice(&self.psg_tone0.to_le_bytes());
        out
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), &'static str> {
        let expect = 4 + 0x2000 + 0x4000 + 32 + 16 + 17 + 8;
        if data.len() != expect || &data[0..4] != STATE_MAGIC {
            return Err("Invalid SMS/GG save state");
        }
        let mut p = 4;
        self.ram.copy_from_slice(&data[p..p + 0x2000]); p += 0x2000;
        self.vram.copy_from_slice(&data[p..p + 0x4000]); p += 0x4000;
        self.cram.copy_from_slice(&data[p..p + 32]); p += 32;
        self.vdp_regs.copy_from_slice(&data[p..p + 16]); p += 16;
        self.a = data[p]; self.f = data[p + 1]; self.b = data[p + 2]; self.c = data[p + 3];
        self.d = data[p + 4]; self.e = data[p + 5]; self.h = data[p + 6]; self.l = data[p + 7];
        self.iff1 = data[p + 8] != 0; self.halted = data[p + 9] != 0;
        self.vdp_code = data[p + 10]; self.vdp_latch = data[p + 11] != 0;
        self.vdp_status = data[p + 12]; self.psg_vol0 = data[p + 13];
        self.banks = [data[p + 14] as usize, data[p + 15] as usize, data[p + 16] as usize];
        p += 17;
        self.sp = u16::from_le_bytes([data[p], data[p + 1]]);
        self.pc = u16::from_le_bytes([data[p + 2], data[p + 3]]);
        self.vdp_addr = u16::from_le_bytes([data[p + 4], data[p + 5]]);
        self.psg_tone0 = u16::from_le_bytes([data[p + 6], data[p + 7]]);
        Ok(())
    }
}
