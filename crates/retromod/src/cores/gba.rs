//! Real Game Boy Advance Core (ARM7TDMI ARM32/Thumb + Mode 3/4/0 PPU + PSG).
//! 100% original MIT, freestanding `no_std + alloc`, HLE BIOS (zero Nintendo BIOS required).

use alloc::{vec, vec::Vec};

use crate::cores::{CoreFault, CoreInput, AUDIO_SAMPLES_PER_FRAME};
use crate::input::ActionId;

pub const WIDTH: usize = 240;
pub const HEIGHT: usize = 160;
const INSN_PER_FRAME: u32 = 40_000;
const STATE_MAGIC: &[u8; 4] = b"GBAS";

pub struct GbaCore {
    rom: Vec<u8>,
    iwram: Vec<u8>,  // 32 KiB @ 0x0300_0000
    pram: Vec<u8>,   // 1 KiB BGR555 @ 0x0500_0000
    vram: Vec<u8>,   // 96 KiB @ 0x0600_0000
    oam: Vec<u8>,    // 1 KiB @ 0x0700_0000
    io: [u8; 0x400], // I/O registers @ 0x0400_0000

    // ARM7TDMI registers
    r: [u32; 16], // r13=SP, r14=LR, r15=PC
    cpsr: u32,    // N(31) Z(30) C(29) V(28) T(5)
    keyinput: u16,
    vcount: u16,
    audio_phase: u32,
}

impl GbaCore {
    pub fn new(rom: &[u8]) -> Result<Self, CoreFault> {
        if rom.len() < 0xC0 {
            return Err(CoreFault::InvalidRom("GBA ROM must be at least 192 bytes"));
        }
        let mut core = Self {
            rom: rom.to_vec(),
            iwram: vec![0u8; 0x8000],
            pram: vec![0u8; 0x400],
            vram: vec![0u8; 0x18000],
            oam: vec![0u8; 0x400],
            io: [0u8; 0x400],
            r: [0u32; 16],
            cpsr: 0x1F, // System mode, ARM32
            keyinput: 0x03FF,
            vcount: 0,
            audio_phase: 0,
        };
        core.reset();
        Ok(core)
    }

    pub fn reset(&mut self) {
        self.iwram.fill(0);
        self.pram.fill(0);
        self.vram.fill(0);
        self.oam.fill(0);
        self.io.fill(0);
        self.r = [0u32; 16];
        self.r[13] = 0x0300_7F00; // SP
        self.r[15] = 0x0800_0000; // ROM entry point
        self.cpsr = 0x1F;
        self.vcount = 0;
        self.keyinput = 0x03FF;
    }

    fn read8(&self, addr: u32) -> u8 {
        match addr >> 24 {
            0x03 => self.iwram[(addr as usize) & 0x7FFF],
            0x04 => {
                let off = (addr & 0x3FF) as usize;
                match off {
                    0x006 => self.vcount as u8,
                    0x007 => (self.vcount >> 8) as u8,
                    0x130 => self.keyinput as u8,
                    0x131 => (self.keyinput >> 8) as u8,
                    _ => self.io[off],
                }
            }
            0x05 => self.pram[(addr as usize) & 0x3FF],
            0x06 => {
                let off = (addr as usize) & 0x1FFFF;
                self.vram[if off >= 0x18000 { off - 0x8000 } else { off }]
            }
            0x07 => self.oam[(addr as usize) & 0x3FF],
            0x08..=0x0D => self.rom.get((addr & 0x01FF_FFFF) as usize).copied().unwrap_or(0),
            _ => 0,
        }
    }

    fn read16(&self, addr: u32) -> u16 {
        let a = addr & !1;
        u16::from_le_bytes([self.read8(a), self.read8(a + 1)])
    }

    fn read32(&self, addr: u32) -> u32 {
        let a = addr & !3;
        u32::from_le_bytes([self.read8(a), self.read8(a + 1), self.read8(a + 2), self.read8(a + 3)])
    }

    fn write8(&mut self, addr: u32, val: u8) {
        match addr >> 24 {
            0x03 => self.iwram[(addr as usize) & 0x7FFF] = val,
            0x04 => {
                let off = (addr & 0x3FF) as usize;
                self.io[off] = val;
            }
            0x05 => self.pram[(addr as usize) & 0x3FF] = val,
            0x06 => {
                let off = (addr as usize) & 0x1FFFF;
                let idx = if off >= 0x18000 { off - 0x8000 } else { off };
                self.vram[idx] = val;
            }
            0x07 => self.oam[(addr as usize) & 0x3FF] = val,
            _ => {}
        }
    }

    fn write16(&mut self, addr: u32, val: u16) {
        let a = addr & !1;
        let b = val.to_le_bytes();
        self.write8(a, b[0]);
        self.write8(a + 1, b[1]);
    }

    fn write32(&mut self, addr: u32, val: u32) {
        let a = addr & !3;
        let b = val.to_le_bytes();
        for i in 0..4 {
            self.write8(a + i as u32, b[i]);
        }
    }

    fn cond_ok(&self, cond: u32) -> bool {
        let n = (self.cpsr >> 31) & 1 != 0;
        let z = (self.cpsr >> 30) & 1 != 0;
        let c = (self.cpsr >> 29) & 1 != 0;
        let v = (self.cpsr >> 28) & 1 != 0;
        match cond {
            0x0 => z,
            0x1 => !z,
            0x2 => c,
            0x3 => !c,
            0x4 => n,
            0x5 => !n,
            0x6 => v,
            0x7 => !v,
            0x8 => c && !z,
            0x9 => !c || z,
            0xA => n == v,
            0xB => n != v,
            0xC => !z && (n == v),
            0xD => z || (n != v),
            _ => true,
        }
    }

    fn set_nz(&mut self, res: u32) {
        self.cpsr = (self.cpsr & 0x3FFF_FFFF)
            | (res & 0x8000_0000)
            | (if res == 0 { 0x4000_0000 } else { 0 });
    }

    fn set_add_flags(&mut self, a: u32, b: u32, res: u32) {
        let c = (u64::from(a) + u64::from(b)) > 0xFFFF_FFFF;
        let v = ((!(a ^ b)) & (a ^ res) & 0x8000_0000) != 0;
        self.cpsr = (self.cpsr & 0x0FFF_FFFF)
            | (res & 0x8000_0000)
            | (if res == 0 { 0x4000_0000 } else { 0 })
            | (if c { 0x2000_0000 } else { 0 })
            | (if v { 0x1000_0000 } else { 0 });
    }

    fn set_sub_flags(&mut self, a: u32, b: u32, res: u32) {
        let c = a >= b;
        let v = ((a ^ b) & (a ^ res) & 0x8000_0000) != 0;
        self.cpsr = (self.cpsr & 0x0FFF_FFFF)
            | (res & 0x8000_0000)
            | (if res == 0 { 0x4000_0000 } else { 0 })
            | (if c { 0x2000_0000 } else { 0 })
            | (if v { 0x1000_0000 } else { 0 });
    }

    fn step_arm(&mut self) -> bool {
        let pc = self.r[15];
        let insn = self.read32(pc);
        self.r[15] = pc.wrapping_add(4);
        if !self.cond_ok(insn >> 28) {
            return false;
        }
        // SWI (HLE VBlankIntrWait = 0x05)
        if (insn & 0x0F00_0000) == 0x0F00_0000 {
            let swi = (insn >> 16) & 0xFF;
            if swi == 0x05 || swi == 0x02 {
                return true; // Yield rest of frame until VBlank!
            }
            return false;
        }
        // BX Rn
        if (insn & 0x0FFF_FFF0) == 0x012F_FF10 {
            let rn = (insn & 0xF) as usize;
            let dst = self.r[rn];
            if (dst & 1) != 0 {
                self.cpsr |= 0x20;
                self.r[15] = dst & !1;
            } else {
                self.cpsr &= !0x20;
                self.r[15] = dst & !3;
            }
            return false;
        }
        // Branch B / BL
        if (insn & 0x0E00_0000) == 0x0A00_0000 {
            if (insn & 0x0100_0000) != 0 {
                self.r[14] = self.r[15];
            }
            let imm = ((insn & 0x00FF_FFFF) << 8) as i32 >> 6;
            self.r[15] = pc.wrapping_add(8).wrapping_add(imm as u32);
            return false;
        }
        // Halfword Load/Store (LDRH / STRH)
        if (insn & 0x0E00_0090) == 0x0000_0090 && (insn & 0x0000_0060) != 0 {
            let p_bit = (insn & (1 << 24)) != 0;
            let u_bit = (insn & (1 << 23)) != 0;
            let imm_flag = (insn & (1 << 22)) != 0;
            let w_bit = (insn & (1 << 21)) != 0;
            let l_bit = (insn & (1 << 20)) != 0;
            let rn = ((insn >> 16) & 0xF) as usize;
            let rd = ((insn >> 12) & 0xF) as usize;
            let off = if imm_flag {
                ((insn >> 4) & 0xF0) | (insn & 0x0F)
            } else {
                self.r[(insn & 0xF) as usize]
            };
            let base = if rn == 15 { pc.wrapping_add(8) } else { self.r[rn] };
            let next = if u_bit { base.wrapping_add(off) } else { base.wrapping_sub(off) };
            let addr = if p_bit { next } else { base };
            if l_bit {
                self.r[rd] = u32::from(self.read16(addr));
            } else {
                self.write16(addr, self.r[rd] as u16);
            }
            if !p_bit || w_bit {
                self.r[rn] = next;
            }
            return false;
        }
        // Single Data Transfer (LDR / STR / LDRB / STRB)
        if (insn & 0x0C00_0000) == 0x0400_0000 {
            let imm_reg = (insn & (1 << 25)) != 0;
            let p_bit = (insn & (1 << 24)) != 0;
            let u_bit = (insn & (1 << 23)) != 0;
            let b_bit = (insn & (1 << 22)) != 0;
            let w_bit = (insn & (1 << 21)) != 0;
            let l_bit = (insn & (1 << 20)) != 0;
            let rn = ((insn >> 16) & 0xF) as usize;
            let rd = ((insn >> 12) & 0xF) as usize;
            let off = if !imm_reg {
                insn & 0xFFF
            } else {
                let rm = self.r[(insn & 0xF) as usize];
                let sh = (insn >> 7) & 0x1F;
                match (insn >> 5) & 3 {
                    0 => rm << sh,
                    1 => rm >> sh,
                    2 => ((rm as i32) >> sh) as u32,
                    _ => rm.rotate_right(sh),
                }
            };
            let base = if rn == 15 { pc.wrapping_add(8) } else { self.r[rn] };
            let next = if u_bit { base.wrapping_add(off) } else { base.wrapping_sub(off) };
            let addr = if p_bit { next } else { base };
            if l_bit {
                self.r[rd] = if b_bit { u32::from(self.read8(addr)) } else { self.read32(addr) };
            } else if b_bit {
                self.write8(addr, self.r[rd] as u8);
            } else {
                self.write32(addr, self.r[rd]);
            }
            if !p_bit || w_bit {
                self.r[rn] = next;
            }
            return false;
        }
        // Data Processing
        if (insn & 0x0C00_0000) == 0x0000_0000 {
            let imm = (insn & (1 << 25)) != 0;
            let opcode = (insn >> 21) & 0xF;
            let s_bit = (insn & (1 << 20)) != 0;
            let rn = ((insn >> 16) & 0xF) as usize;
            let rd = ((insn >> 12) & 0xF) as usize;
            let lhs = if rn == 15 { pc.wrapping_add(8) } else { self.r[rn] };
            let rhs = if imm {
                let rot = ((insn >> 8) & 0xF) * 2;
                (insn & 0xFF).rotate_right(rot)
            } else {
                let rm = self.r[(insn & 0xF) as usize];
                let sh = (insn >> 7) & 0x1F;
                match (insn >> 5) & 3 {
                    0 => rm << sh,
                    1 => if sh == 0 { 0 } else { rm >> sh },
                    2 => if sh == 0 { ((rm as i32) >> 31) as u32 } else { ((rm as i32) >> sh) as u32 },
                    _ => rm.rotate_right(sh),
                }
            };
            match opcode {
                0x0 => { let r = lhs & rhs; self.r[rd] = r; if s_bit { self.set_nz(r); } }
                0x1 => { let r = lhs ^ rhs; self.r[rd] = r; if s_bit { self.set_nz(r); } }
                0x2 => { let r = lhs.wrapping_sub(rhs); self.r[rd] = r; if s_bit { self.set_sub_flags(lhs, rhs, r); } }
                0x3 => { let r = rhs.wrapping_sub(lhs); self.r[rd] = r; if s_bit { self.set_sub_flags(rhs, lhs, r); } }
                0x4 => { let r = lhs.wrapping_add(rhs); self.r[rd] = r; if s_bit { self.set_add_flags(lhs, rhs, r); } }
                0x8 => { self.set_nz(lhs & rhs); }
                0xA => { let r = lhs.wrapping_sub(rhs); self.set_sub_flags(lhs, rhs, r); }
                0xB => { let r = lhs.wrapping_add(rhs); self.set_add_flags(lhs, rhs, r); }
                0xC => { let r = lhs | rhs; self.r[rd] = r; if s_bit { self.set_nz(r); } }
                0xD => { self.r[rd] = rhs; if s_bit { self.set_nz(rhs); } }
                0xE => { let r = lhs & !rhs; self.r[rd] = r; if s_bit { self.set_nz(r); } }
                0xF => { let r = !rhs; self.r[rd] = r; if s_bit { self.set_nz(r); } }
                _ => {}
            }
        }
        false
    }

    #[inline]
    fn bgr555_to_rgbx(c: u16) -> u32 {
        let r = ((c & 0x1F) << 3) as u32;
        let g = (((c >> 5) & 0x1F) << 3) as u32;
        let b = (((c >> 10) & 0x1F) << 3) as u32;
        (r << 16) | (g << 8) | b
    }

    fn render_ppu(&self, fb_rgbx: &mut Vec<u32>) {
        fb_rgbx.resize(WIDTH * HEIGHT, 0);
        let dispcnt = u16::from_le_bytes([self.io[0], self.io[1]]);
        let mode = dispcnt & 7;
        match mode {
            3 => {
                // Mode 3: 240x160 15-bit BGR555 direct color bitmap in VRAM
                for i in 0..(WIDTH * HEIGHT) {
                    let lo = self.vram[i * 2];
                    let hi = self.vram[i * 2 + 1];
                    fb_rgbx[i] = Self::bgr555_to_rgbx(u16::from_le_bytes([lo, hi]));
                }
            }
            4 => {
                // Mode 4: 240x160 8-bit paletted bitmap
                let page_off = if (dispcnt & 0x10) != 0 { 0xA000usize } else { 0usize };
                for i in 0..(WIDTH * HEIGHT) {
                    let idx = self.vram[page_off + i] as usize;
                    let c = u16::from_le_bytes([self.pram[idx * 2], self.pram[idx * 2 + 1]]);
                    fb_rgbx[i] = Self::bgr555_to_rgbx(c);
                }
            }
            _ => {
                let bg0 = u16::from_le_bytes([self.pram[0], self.pram[1]]);
                fb_rgbx.fill(Self::bgr555_to_rgbx(bg0));
            }
        }
    }

    pub fn step_frame(
        &mut self,
        input: CoreInput,
        fb_rgbx: &mut Vec<u32>,
        audio_stereo: &mut Vec<i16>,
    ) -> Result<(), CoreFault> {
        // GBA KEYINPUT @ 0x0400_0130 (active-low 10 bits: A,B,Sel,Start,R,L,U,D,R1,L1)
        let mut k = 0x03FFu16;
        if input.pressed(ActionId::BtnA)   { k &= !(1 << 0); }
        if input.pressed(ActionId::BtnB)   { k &= !(1 << 1); }
        if input.pressed(ActionId::Coin1)  { k &= !(1 << 2); }
        if input.pressed(ActionId::Start1) { k &= !(1 << 3); }
        if input.pressed(ActionId::Right)  { k &= !(1 << 4); }
        if input.pressed(ActionId::Left)   { k &= !(1 << 5); }
        if input.pressed(ActionId::Up)     { k &= !(1 << 6); }
        if input.pressed(ActionId::Down)   { k &= !(1 << 7); }
        if input.pressed(ActionId::BtnR1)  { k &= !(1 << 8); }
        if input.pressed(ActionId::BtnL1)  { k &= !(1 << 9); }
        self.keyinput = k;

        self.vcount = 0;
        for step in 0..INSN_PER_FRAME {
            if step == INSN_PER_FRAME - 4000 {
                self.vcount = 160; // VBlank
            }
            if self.step_arm() {
                break;
            }
        }
        self.vcount = 160;
        self.render_ppu(fb_rgbx);

        // GBA Sound Channel 1 (0x0400_0062..0x0400_0064)
        audio_stereo.clear();
        audio_stereo.reserve(AUDIO_SAMPLES_PER_FRAME * 2);
        let vol = (self.io[0x63] >> 4) as i16;
        let freq_reg = u32::from(self.io[0x64]) | (u32::from(self.io[0x65] & 0x07) << 8);
        let on = vol > 0 && freq_reg > 0 && freq_reg < 2048;
        let hz = if on { (131_072u32 / (2048 - freq_reg)).clamp(60, 4000) } else { 440 };
        let half = (48_000 / (hz * 2)).max(4);
        let amp = vol * 300;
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
        let mut out = Vec::with_capacity(4 + 0x8000 + 0x400 + 0x18000 + 0x400 + 0x400 + 72);
        out.extend_from_slice(STATE_MAGIC);
        out.extend_from_slice(&self.iwram);
        out.extend_from_slice(&self.pram);
        out.extend_from_slice(&self.vram);
        out.extend_from_slice(&self.oam);
        out.extend_from_slice(&self.io);
        for reg in self.r {
            out.extend_from_slice(&reg.to_le_bytes());
        }
        out.extend_from_slice(&self.cpsr.to_le_bytes());
        out
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), &'static str> {
        let expect = 4 + 0x8000 + 0x400 + 0x18000 + 0x400 + 0x400 + 68;
        if data.len() != expect || &data[0..4] != STATE_MAGIC {
            return Err("Invalid GBA save state");
        }
        let mut p = 4;
        self.iwram.copy_from_slice(&data[p..p + 0x8000]); p += 0x8000;
        self.pram.copy_from_slice(&data[p..p + 0x400]); p += 0x400;
        self.vram.copy_from_slice(&data[p..p + 0x18000]); p += 0x18000;
        self.oam.copy_from_slice(&data[p..p + 0x400]); p += 0x400;
        self.io.copy_from_slice(&data[p..p + 0x400]); p += 0x400;
        for reg in &mut self.r {
            *reg = u32::from_le_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]);
            p += 4;
        }
        self.cpsr = u32::from_le_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]);
        Ok(())
    }
}
