//! Real Super Nintendo / Super Famicom Core (WDC 65C816 CPU + S-PPU BG1/OAM + Tone APU).
//! 100% original MIT, freestanding `no_std + alloc`, LoROM + auto SMC copier-header strip.

use alloc::{vec, vec::Vec};

use crate::cores::{CoreFault, CoreInput, AUDIO_SAMPLES_PER_FRAME};
use crate::input::ActionId;

pub const WIDTH: usize = 256;
pub const HEIGHT: usize = 224;
const CYCLES_PER_FRAME: u32 = 30_000;
const STATE_MAGIC: &[u8; 4] = b"SNST";

pub struct SnesCore {
    rom: Vec<u8>,
    wram: Vec<u8>,  // 32 KiB fast low WRAM
    vram: Vec<u8>,  // 64 KiB word-addressed S-PPU VRAM
    cgram: [u8; 512], // 256 BGR555 colors
    oam: [u8; 544],

    // WDC 65C816 CPU
    a: u16,
    x: u16,
    y: u16,
    sp: u16,
    p: u8, // NVMXDIZC
    pc: u16,
    pbr: u8,
    dbr: u8,
    emulation: bool,

    // S-PPU registers
    inidisp: u8,
    bg1sc: u8,
    bg12nba: u8,
    bg1_hofs: u16,
    bg1_vofs: u16,
    bg1_latch: bool,
    vmain: u8,
    vmadd: u16,
    cgadd: u16,
    oamadd: u16,
    tm: u8,
    nmitimen: u8,
    rdnmi: u8,
    joy1: u16,
    apu_tone: u8,
    apu_vol: u8,
    audio_phase: u32,
}

impl SnesCore {
    pub fn new(rom: &[u8]) -> Result<Self, CoreFault> {
        if rom.len() < 0x8000 {
            return Err(CoreFault::InvalidRom("SNES ROM must be at least 32 KiB"));
        }
        // Strip optional 512-byte SMC copier header automatically
        let clean = if (rom.len() % 1024) == 512 {
            &rom[512..]
        } else {
            rom
        };
        let mut core = Self {
            rom: clean.to_vec(),
            wram: vec![0u8; 0x8000],
            vram: vec![0u8; 0x10000],
            cgram: [0u8; 512],
            oam: [0xE0u8; 544],
            a: 0, x: 0, y: 0, sp: 0x01FF, p: 0x34, pc: 0x8000,
            pbr: 0, dbr: 0, emulation: true,
            inidisp: 0x0F, bg1sc: 0, bg12nba: 0, bg1_hofs: 0, bg1_vofs: 0,
            bg1_latch: false, vmain: 0x80, vmadd: 0, cgadd: 0, oamadd: 0,
            tm: 0x11, nmitimen: 0, rdnmi: 0, joy1: 0,
            apu_tone: 0, apu_vol: 0, audio_phase: 0,
        };
        core.reset();
        Ok(core)
    }

    pub fn reset(&mut self) {
        self.wram.fill(0);
        self.vram.fill(0);
        self.cgram = [0u8; 512];
        self.oam = [0xE0u8; 544];
        self.a = 0; self.x = 0; self.y = 0;
        self.sp = 0x01FF; self.p = 0x34;
        self.pbr = 0; self.dbr = 0; self.emulation = true;
        self.inidisp = 0x0F; self.tm = 0x11; self.nmitimen = 0; self.rdnmi = 0;
        self.apu_vol = 0; self.apu_tone = 0;
        let lo = self.read8(0, 0xFFFC);
        let hi = self.read8(0, 0xFFFD);
        self.pc = u16::from_le_bytes([lo, hi]);
    }

    #[inline] fn m8(&self) -> bool { self.emulation || (self.p & 0x20) != 0 }
    #[inline] fn x8(&self) -> bool { self.emulation || (self.p & 0x10) != 0 }

    fn read8(&mut self, bank: u8, addr: u16) -> u8 {
        match addr {
            0x0000..=0x1FFF if bank < 0x40 || bank == 0x7E => self.wram[addr as usize],
            0x2140 => self.apu_tone,
            0x2141 => self.apu_vol,
            0x4210 => {
                let r = self.rdnmi;
                self.rdnmi &= !0x80;
                r
            }
            0x4218 => self.joy1 as u8,
            0x4219 => (self.joy1 >> 8) as u8,
            0x8000..=0xFFFF => {
                let rom_off = ((bank as usize & 0x7F) * 0x8000 + (addr as usize - 0x8000)) % self.rom.len();
                self.rom[rom_off]
            }
            _ => 0,
        }
    }

    fn write8(&mut self, bank: u8, addr: u16, val: u8) {
        match addr {
            0x0000..=0x1FFF if bank < 0x40 || bank == 0x7E => self.wram[addr as usize] = val,
            0x2100 => self.inidisp = val,
            0x2102 => self.oamadd = (self.oamadd & 0xFF00) | (u16::from(val) << 1),
            0x2103 => self.oamadd = (self.oamadd & 0x01FF) | (u16::from(val & 1) << 9),
            0x2104 => {
                let idx = (self.oamadd as usize) % self.oam.len();
                self.oam[idx] = val;
                self.oamadd = self.oamadd.wrapping_add(1) % (self.oam.len() as u16);
            }
            0x2107 => self.bg1sc = val,
            0x210B => self.bg12nba = val,
            0x210D => {
                if !self.bg1_latch { self.bg1_hofs = u16::from(val); }
                else { self.bg1_hofs |= u16::from(val & 3) << 8; }
                self.bg1_latch = !self.bg1_latch;
            }
            0x210E => {
                if !self.bg1_latch { self.bg1_vofs = u16::from(val); }
                else { self.bg1_vofs |= u16::from(val & 3) << 8; }
                self.bg1_latch = !self.bg1_latch;
            }
            0x2115 => self.vmain = val,
            0x2116 => self.vmadd = (self.vmadd & 0xFF00) | u16::from(val),
            0x2117 => self.vmadd = (self.vmadd & 0x00FF) | (u16::from(val) << 8),
            0x2118 => {
                let idx = ((self.vmadd as usize) * 2) & 0xFFFE;
                self.vram[idx] = val;
                if (self.vmain & 0x80) == 0 { self.vmadd = self.vmadd.wrapping_add(1); }
            }
            0x2119 => {
                let idx = (((self.vmadd as usize) * 2) + 1) & 0xFFFF;
                self.vram[idx] = val;
                if (self.vmain & 0x80) != 0 { self.vmadd = self.vmadd.wrapping_add(1); }
            }
            0x2121 => self.cgadd = u16::from(val) * 2,
            0x2122 => {
                let idx = (self.cgadd as usize) & 0x1FF;
                self.cgram[idx] = val;
                self.cgadd = self.cgadd.wrapping_add(1) & 0x1FF;
            }
            0x212C => self.tm = val,
            0x2140 => self.apu_tone = val,
            0x2141 => self.apu_vol = val,
            0x4200 => self.nmitimen = val,
            _ => {}
        }
    }

    fn fetch8(&mut self) -> u8 { let b = self.pbr; let p = self.pc; self.pc = p.wrapping_add(1); self.read8(b, p) }
    fn fetch16(&mut self) -> u16 { let lo = self.fetch8(); let hi = self.fetch8(); u16::from_le_bytes([lo, hi]) }
    fn push8(&mut self, v: u8) { let sp = self.sp; self.write8(0, sp, v); self.sp = sp.wrapping_sub(1); }
    fn pop8(&mut self) -> u8 { self.sp = self.sp.wrapping_add(1); let sp = self.sp; self.read8(0, sp) }
    fn set_zn8(&mut self, v: u8) { self.p = (self.p & !0x82) | (if v == 0 { 2 } else { 0 }) | (v & 0x80); }

    fn trigger_nmi(&mut self) {
        if !self.emulation { self.push8(self.pbr); }
        let pc = self.pc;
        self.push8((pc >> 8) as u8);
        self.push8(pc as u8);
        self.push8(self.p);
        self.p |= 0x04;
        let vec = if self.emulation { 0xFFFA } else { 0xFFEA };
        let lo = self.read8(0, vec);
        let hi = self.read8(0, vec + 1);
        self.pbr = 0;
        self.pc = u16::from_le_bytes([lo, hi]);
    }

    fn step_cpu(&mut self) -> u32 {
        let op = self.fetch8();
        match op {
            0xEA => 2,
            0x18 => { self.p &= !0x01; 2 }
            0x38 => { self.p |= 0x01; 2 }
            0x78 => { self.p |= 0x04; 2 }
            0x58 => { self.p &= !0x04; 2 }
            0xFB => {
                // XCE: exchange Carry and Emulation flag
                let c = (self.p & 1) != 0;
                self.p = (self.p & !1) | u8::from(self.emulation);
                self.emulation = c;
                if self.emulation { self.p |= 0x30; }
                2
            }
            0xC2 => { let m = self.fetch8(); self.p &= !m; 3 } // REP
            0xE2 => { let m = self.fetch8(); self.p |= m; 3 }  // SEP
            0xA9 => {
                if self.m8() { let v = self.fetch8(); self.a = (self.a & 0xFF00) | u16::from(v); self.set_zn8(v); 2 }
                else { let v = self.fetch16(); self.a = v; self.p = (self.p & !0x82) | (if v == 0 { 2 } else { 0 }) | (((v >> 8) as u8) & 0x80); 3 }
            }
            0xA2 => {
                if self.x8() { let v = self.fetch8(); self.x = u16::from(v); self.set_zn8(v); 2 }
                else { let v = self.fetch16(); self.x = v; 3 }
            }
            0xA0 => {
                if self.x8() { let v = self.fetch8(); self.y = u16::from(v); self.set_zn8(v); 2 }
                else { let v = self.fetch16(); self.y = v; 3 }
            }
            0xA5 => { let dp = u16::from(self.fetch8()); let v = self.read8(0, dp); self.a = (self.a & 0xFF00) | u16::from(v); self.set_zn8(v); 3 }
            0xAD => { let a = self.fetch16(); let b = self.dbr; let v = self.read8(b, a); self.a = (self.a & 0xFF00) | u16::from(v); self.set_zn8(v); 4 }
            0x85 => { let dp = u16::from(self.fetch8()); self.write8(0, dp, self.a as u8); 3 }
            0x8D => { let a = self.fetch16(); let b = self.dbr; self.write8(b, a, self.a as u8); 4 }
            0x8E => { let a = self.fetch16(); let b = self.dbr; self.write8(b, a, self.x as u8); 4 }
            0x8C => { let a = self.fetch16(); let b = self.dbr; self.write8(b, a, self.y as u8); 4 }
            0x9C => { let a = self.fetch16(); let b = self.dbr; self.write8(b, a, 0); 4 } // STZ abs
            0x64 => { let dp = u16::from(self.fetch8()); self.write8(0, dp, 0); 3 }       // STZ dp
            0xE6 => { let dp = u16::from(self.fetch8()); let v = self.read8(0, dp).wrapping_add(1); self.write8(0, dp, v); self.set_zn8(v); 5 }
            0xC6 => { let dp = u16::from(self.fetch8()); let v = self.read8(0, dp).wrapping_sub(1); self.write8(0, dp, v); self.set_zn8(v); 5 }
            0xE8 => { self.x = self.x.wrapping_add(1); if self.x8() { self.x &= 0xFF; } self.set_zn8(self.x as u8); 2 }
            0xCA => { self.x = self.x.wrapping_sub(1); if self.x8() { self.x &= 0xFF; } self.set_zn8(self.x as u8); 2 }
            0xC8 => { self.y = self.y.wrapping_add(1); if self.x8() { self.y &= 0xFF; } self.set_zn8(self.y as u8); 2 }
            0x88 => { self.y = self.y.wrapping_sub(1); if self.x8() { self.y &= 0xFF; } self.set_zn8(self.y as u8); 2 }
            0x29 => { let v = self.fetch8(); let r = (self.a as u8) & v; self.a = (self.a & 0xFF00) | u16::from(r); self.set_zn8(r); 2 }
            0x09 => { let v = self.fetch8(); let r = (self.a as u8) | v; self.a = (self.a & 0xFF00) | u16::from(r); self.set_zn8(r); 2 }
            0xD0 => { let rel = self.fetch8() as i8; if (self.p & 2) == 0 { self.pc = self.pc.wrapping_add(rel as i16 as u16); } 3 }
            0xF0 => { let rel = self.fetch8() as i8; if (self.p & 2) != 0 { self.pc = self.pc.wrapping_add(rel as i16 as u16); } 3 }
            0x80 => { let rel = self.fetch8() as i8; self.pc = self.pc.wrapping_add(rel as i16 as u16); 3 } // BRA
            0x4C => { self.pc = self.fetch16(); 3 }
            0x40 => {
                self.p = self.pop8();
                let lo = self.pop8();
                let hi = self.pop8();
                if !self.emulation { self.pbr = self.pop8(); }
                self.pc = u16::from_le_bytes([lo, hi]);
                6
            }
            _ => 2,
        }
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
        let bg0 = u16::from_le_bytes([self.cgram[0], self.cgram[1]]);
        fb_rgbx.fill(Self::bgr555_to_rgbx(bg0));
        if (self.inidisp & 0x80) != 0 {
            return;
        }
        // BG1 4bpp tilemap (32x32)
        if (self.tm & 0x01) != 0 {
            let map_base = ((self.bg1sc as usize & 0xFC) << 9) & 0xF800;
            let chr_base = ((self.bg12nba as usize & 0x0F) << 13) & 0xE000;
            for py in 0..HEIGHT {
                let sy = (py + self.bg1_vofs as usize) & 0xFF;
                let ty = sy >> 3;
                let fy = sy & 7;
                for px in 0..WIDTH {
                    let sx = (px + self.bg1_hofs as usize) & 0xFF;
                    let tx = sx >> 3;
                    let fx = sx & 7;
                    let e_off = (map_base + (ty * 32 + tx) * 2) & 0xFFFE;
                    let entry = u16::from_le_bytes([self.vram[e_off], self.vram[e_off + 1]]);
                    let tile = (entry & 0x3FF) as usize;
                    let pal = ((entry >> 10) & 7) as usize;
                    let bit = 7 - fx;
                    let t_off = (chr_base + tile * 32) & 0xFFE0;
                    let p0 = (self.vram[(t_off + fy * 2) & 0xFFFF] >> bit) & 1;
                    let p1 = (self.vram[(t_off + fy * 2 + 1) & 0xFFFF] >> bit) & 1;
                    let p2 = (self.vram[(t_off + 16 + fy * 2) & 0xFFFF] >> bit) & 1;
                    let p3 = (self.vram[(t_off + 16 + fy * 2 + 1) & 0xFFFF] >> bit) & 1;
                    let cid = (p0 | (p1 << 1) | (p2 << 2) | (p3 << 3)) as usize;
                    if cid != 0 {
                        let ci = (pal * 16 + cid) * 2;
                        let col = u16::from_le_bytes([self.cgram[ci & 0x1FE], self.cgram[(ci + 1) & 0x1FF]]);
                        fb_rgbx[py * WIDTH + px] = Self::bgr555_to_rgbx(col);
                    }
                }
            }
        }
        // OAM Sprites (8x8 4bpp, palette 128..255)
        if (self.tm & 0x10) != 0 {
            for i in 0..128usize {
                let sx = self.oam[i * 4] as usize;
                let sy = self.oam[i * 4 + 1] as usize;
                if sy >= HEIGHT { continue; }
                let tile = self.oam[i * 4 + 2] as usize;
                let attr = self.oam[i * 4 + 3];
                let pal = ((attr >> 1) & 7) as usize;
                let t_off = (tile * 32) & 0xFFE0;
                for row in 0..8usize {
                    let py = sy + row;
                    if py >= HEIGHT { continue; }
                    for col in 0..8usize {
                        let px = sx + col;
                        if px >= WIDTH { continue; }
                        let bit = 7 - col;
                        let p0 = (self.vram[(t_off + row * 2) & 0xFFFF] >> bit) & 1;
                        let p1 = (self.vram[(t_off + row * 2 + 1) & 0xFFFF] >> bit) & 1;
                        let p2 = (self.vram[(t_off + 16 + row * 2) & 0xFFFF] >> bit) & 1;
                        let p3 = (self.vram[(t_off + 16 + row * 2 + 1) & 0xFFFF] >> bit) & 1;
                        let cid = (p0 | (p1 << 1) | (p2 << 2) | (p3 << 3)) as usize;
                        if cid != 0 {
                            let ci = (128 + pal * 16 + cid) * 2;
                            let col = u16::from_le_bytes([self.cgram[ci & 0x1FE], self.cgram[(ci + 1) & 0x1FF]]);
                            fb_rgbx[py * WIDTH + px] = Self::bgr555_to_rgbx(col);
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
        // SNES standard 16-bit JOY1 ($4218/$4219)
        let mut j = 0u16;
        if input.pressed(ActionId::BtnB)   { j |= 1 << 15; }
        if input.pressed(ActionId::BtnY)   { j |= 1 << 14; }
        if input.pressed(ActionId::Coin1)  { j |= 1 << 13; } // Select / Coin
        if input.pressed(ActionId::Start1) { j |= 1 << 12; }
        if input.pressed(ActionId::Up)     { j |= 1 << 11; }
        if input.pressed(ActionId::Down)   { j |= 1 << 10; }
        if input.pressed(ActionId::Left)   { j |= 1 << 9; }
        if input.pressed(ActionId::Right)  { j |= 1 << 8; }
        if input.pressed(ActionId::BtnA)   { j |= 1 << 7; }
        if input.pressed(ActionId::BtnX)   { j |= 1 << 6; }
        if input.pressed(ActionId::BtnL1)  { j |= 1 << 5; }
        if input.pressed(ActionId::BtnR1)  { j |= 1 << 4; }
        self.joy1 = j;

        self.rdnmi &= !0x80;
        let mut cyc = 0u32;
        while cyc < CYCLES_PER_FRAME - 4000 {
            cyc += self.step_cpu();
        }
        self.rdnmi |= 0x80;
        if (self.nmitimen & 0x80) != 0 {
            self.trigger_nmi();
        }
        while cyc < CYCLES_PER_FRAME {
            cyc += self.step_cpu();
        }

        self.render_ppu(fb_rgbx);

        // Tone synth from HLE APU registers $2140/$2141
        audio_stereo.clear();
        audio_stereo.reserve(AUDIO_SAMPLES_PER_FRAME * 2);
        let on = self.apu_vol > 0 && self.apu_tone > 0;
        let hz = if on { (110 + u32::from(self.apu_tone) * 6).clamp(110, 2400) } else { 440 };
        let half = (48_000 / (hz * 2)).max(4);
        let amp = i16::from(self.apu_vol.min(15)) * 300;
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
        let mut out = Vec::with_capacity(4 + 0x8000 + 0x10000 + 512 + 544 + 40);
        out.extend_from_slice(STATE_MAGIC);
        out.extend_from_slice(&self.wram);
        out.extend_from_slice(&self.vram);
        out.extend_from_slice(&self.cgram);
        out.extend_from_slice(&self.oam);
        out.extend_from_slice(&self.a.to_le_bytes());
        out.extend_from_slice(&self.x.to_le_bytes());
        out.extend_from_slice(&self.y.to_le_bytes());
        out.extend_from_slice(&self.sp.to_le_bytes());
        out.extend_from_slice(&self.pc.to_le_bytes());
        out.extend_from_slice(&[
            self.p, self.pbr, self.dbr, u8::from(self.emulation),
            self.inidisp, self.bg1sc, self.bg12nba, self.tm, self.nmitimen,
            self.apu_tone, self.apu_vol,
        ]);
        out
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), &'static str> {
        let expect = 4 + 0x8000 + 0x10000 + 512 + 544 + 21;
        if data.len() != expect || &data[0..4] != STATE_MAGIC {
            return Err("Invalid SNES save state");
        }
        let mut p = 4;
        self.wram.copy_from_slice(&data[p..p + 0x8000]); p += 0x8000;
        self.vram.copy_from_slice(&data[p..p + 0x10000]); p += 0x10000;
        self.cgram.copy_from_slice(&data[p..p + 512]); p += 512;
        self.oam.copy_from_slice(&data[p..p + 544]); p += 544;
        self.a = u16::from_le_bytes([data[p], data[p + 1]]);
        self.x = u16::from_le_bytes([data[p + 2], data[p + 3]]);
        self.y = u16::from_le_bytes([data[p + 4], data[p + 5]]);
        self.sp = u16::from_le_bytes([data[p + 6], data[p + 7]]);
        self.pc = u16::from_le_bytes([data[p + 8], data[p + 9]]);
        p += 10;
        self.p = data[p]; self.pbr = data[p + 1]; self.dbr = data[p + 2];
        self.emulation = data[p + 3] != 0; self.inidisp = data[p + 4];
        self.bg1sc = data[p + 5]; self.bg12nba = data[p + 6];
        self.tm = data[p + 7]; self.nmitimen = data[p + 8];
        self.apu_tone = data[p + 9]; self.apu_vol = data[p + 10];
        Ok(())
    }
}
