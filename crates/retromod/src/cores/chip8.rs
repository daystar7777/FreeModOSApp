//! Complete CHIP-8 Virtual Machine (`no_std + alloc`, 100% original MIT).
//!
//! Features: 4 KiB RAM, V0..VF registers, 16-level call stack, built-in 4x5 hex font,
//! 64x32 XOR sprite framebuffer, 60 Hz delay & sound timers, 48 kHz square-wave audio,
//! arcade coin/keypad integration, and binary save-state snapshots.

use alloc::vec::Vec;

use crate::cores::{CoreFault, CoreInput, AUDIO_SAMPLES_PER_FRAME};
use crate::input::ActionId;

pub const WIDTH: usize = 64;
pub const HEIGHT: usize = 32;
const ROM_LOAD_ADDR: usize = 0x200;
const CYCLES_PER_FRAME: usize = 40;
const STATE_MAGIC: &[u8; 4] = b"C8ST";

const FONT_4X5: [u8; 80] = [
    0xF0, 0x90, 0x90, 0x90, 0xF0, // 0
    0x20, 0x60, 0x20, 0x20, 0x70, // 1
    0xF0, 0x10, 0xF0, 0x80, 0xF0, // 2
    0xF0, 0x10, 0xF0, 0x10, 0xF0, // 3
    0x90, 0x90, 0xF0, 0x10, 0x10, // 4
    0xF0, 0x80, 0xF0, 0x10, 0xF0, // 5
    0xF0, 0x80, 0xF0, 0x90, 0xF0, // 6
    0xF0, 0x10, 0x20, 0x40, 0x40, // 7
    0xF0, 0x90, 0xF0, 0x90, 0xF0, // 8
    0xF0, 0x90, 0xF0, 0x10, 0xF0, // 9
    0xF0, 0x90, 0xF0, 0x90, 0x90, // A
    0xE0, 0x90, 0xE0, 0x90, 0xE0, // B
    0xF0, 0x80, 0x80, 0x80, 0xF0, // C
    0xE0, 0x90, 0x90, 0x90, 0xE0, // D
    0xF0, 0x80, 0xF0, 0x80, 0xF0, // E
    0xF0, 0x80, 0xF0, 0x80, 0x80, // F
];

pub struct Chip8Core {
    rom: Vec<u8>,
    mem: [u8; 4096],
    v: [u8; 16],
    i: u16,
    pc: u16,
    stack: [u16; 16],
    sp: u8,
    dt: u8,
    st: u8,
    vram: [u8; WIDTH * HEIGHT],
    rng: u32,
    audio_phase: u32,
    palette_idx: u8,
}

impl Chip8Core {
    pub fn new(rom: &[u8]) -> Result<Self, CoreFault> {
        if rom.is_empty() || rom.len() > 4096 - ROM_LOAD_ADDR {
            return Err(CoreFault::InvalidRom(
                "CHIP-8 ROM must be 1..3584 bytes",
            ));
        }
        let mut core = Self {
            rom: rom.to_vec(),
            mem: [0; 4096],
            v: [0; 16],
            i: 0,
            pc: ROM_LOAD_ADDR as u16,
            stack: [0; 16],
            sp: 0,
            dt: 0,
            st: 0,
            vram: [0; WIDTH * HEIGHT],
            rng: 0x5EED_C801,
            audio_phase: 0,
            palette_idx: 0,
        };
        core.reset();
        Ok(core)
    }

    pub fn reset(&mut self) {
        self.mem = [0; 4096];
        self.mem[0x50..0x50 + FONT_4X5.len()].copy_from_slice(&FONT_4X5);
        self.mem[ROM_LOAD_ADDR..ROM_LOAD_ADDR + self.rom.len()].copy_from_slice(&self.rom);
        self.v = [0; 16];
        self.i = 0;
        self.pc = ROM_LOAD_ADDR as u16;
        self.stack = [0; 16];
        self.sp = 0;
        self.dt = 0;
        self.st = 0;
        self.vram = [0; WIDTH * HEIGHT];
        self.rng = 0x5EED_C801;
        self.audio_phase = 0;
    }

    fn next_rand(&mut self) -> u8 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x & 0xFF) as u8
    }

    fn keypad_from_input(inp: CoreInput) -> [bool; 16] {
        // Ergonomic mapping for CHIP-8 games + arcade coin/start:
        // 2=Up, 8=Down, 4=Left, 6=Right, 5=BtnA/Fire, 7=BtnB, 1=Up(P1 paddle), 4=Down(P1),
        // C=Up(P2), D=Down(P2), 0=Start, F=Coin
        let mut k = [false; 16];
        if inp.pressed(ActionId::Up) {
            k[0x2] = true;
            k[0x1] = true;
        }
        if inp.pressed(ActionId::Down) {
            k[0x8] = true;
            k[0x4] = true;
        }
        if inp.pressed(ActionId::Left) {
            k[0x4] = true;
            k[0x7] = true;
        }
        if inp.pressed(ActionId::Right) {
            k[0x6] = true;
            k[0x9] = true;
        }
        if inp.pressed(ActionId::BtnA) {
            k[0x5] = true;
            k[0xA] = true;
        }
        if inp.pressed(ActionId::BtnB) {
            k[0xB] = true;
            k[0xE] = true;
        }
        if inp.pressed(ActionId::BtnX) {
            k[0xC] = true;
        }
        if inp.pressed(ActionId::BtnY) {
            k[0xD] = true;
        }
        if inp.pressed(ActionId::Start1) {
            k[0x0] = true;
        }
        if inp.pressed(ActionId::Coin1) {
            k[0xF] = true;
        }
        if inp.pressed(ActionId::Service) {
            k[0x3] = true;
        }
        k
    }

    fn step_opcode(&mut self, keys: &[bool; 16]) -> Result<(), CoreFault> {
        let pc = self.pc as usize;
        if pc + 1 >= 4096 {
            self.pc = ROM_LOAD_ADDR as u16;
            return Ok(());
        }
        let hi = self.mem[pc];
        let lo = self.mem[pc + 1];
        let op = (u16::from(hi) << 8) | u16::from(lo);
        self.pc = self.pc.wrapping_add(2);

        let nnn = op & 0x0FFF;
        let nn = (op & 0x00FF) as u8;
        let n = (op & 0x000F) as u8;
        let x = ((op >> 8) & 0x0F) as usize;
        let y = ((op >> 4) & 0x0F) as usize;

        match op & 0xF000 {
            0x0000 => match op {
                0x00E0 => self.vram = [0; WIDTH * HEIGHT],
                0x00EE => {
                    if self.sp > 0 {
                        self.sp -= 1;
                        self.pc = self.stack[self.sp as usize];
                    }
                }
                _ => {}
            },
            0x1000 => self.pc = nnn,
            0x2000 => {
                if (self.sp as usize) < self.stack.len() {
                    self.stack[self.sp as usize] = self.pc;
                    self.sp += 1;
                }
                self.pc = nnn;
            }
            0x3000 => {
                if self.v[x] == nn {
                    self.pc = self.pc.wrapping_add(2);
                }
            }
            0x4000 => {
                if self.v[x] != nn {
                    self.pc = self.pc.wrapping_add(2);
                }
            }
            0x5000 => {
                if self.v[x] == self.v[y] {
                    self.pc = self.pc.wrapping_add(2);
                }
            }
            0x6000 => self.v[x] = nn,
            0x7000 => self.v[x] = self.v[x].wrapping_add(nn),
            0x8000 => match n {
                0x0 => self.v[x] = self.v[y],
                0x1 => self.v[x] |= self.v[y],
                0x2 => self.v[x] &= self.v[y],
                0x3 => self.v[x] ^= self.v[y],
                0x4 => {
                    let (sum, carry) = self.v[x].overflowing_add(self.v[y]);
                    self.v[x] = sum;
                    self.v[0xF] = u8::from(carry);
                }
                0x5 => {
                    let (diff, borrow) = self.v[x].overflowing_sub(self.v[y]);
                    self.v[x] = diff;
                    self.v[0xF] = u8::from(!borrow);
                }
                0x6 => {
                    let lsb = self.v[x] & 1;
                    self.v[x] >>= 1;
                    self.v[0xF] = lsb;
                }
                0x7 => {
                    let (diff, borrow) = self.v[y].overflowing_sub(self.v[x]);
                    self.v[x] = diff;
                    self.v[0xF] = u8::from(!borrow);
                }
                0xE => {
                    let msb = (self.v[x] >> 7) & 1;
                    self.v[x] <<= 1;
                    self.v[0xF] = msb;
                }
                _ => {}
            },
            0x9000 => {
                if self.v[x] != self.v[y] {
                    self.pc = self.pc.wrapping_add(2);
                }
            }
            0xA000 => self.i = nnn,
            0xB000 => self.pc = nnn.wrapping_add(u16::from(self.v[0])),
            0xC000 => self.v[x] = self.next_rand() & nn,
            0xD000 => {
                let x0 = (self.v[x] as usize) % WIDTH;
                let y0 = (self.v[y] as usize) % HEIGHT;
                self.v[0xF] = 0;
                for row in 0..(n as usize) {
                    let py = y0 + row;
                    if py >= HEIGHT {
                        break;
                    }
                    let addr = (self.i as usize).wrapping_add(row) & 0x0FFF;
                    let sprite = self.mem[addr];
                    for bit in 0..8usize {
                        let px = x0 + bit;
                        if px >= WIDTH {
                            break;
                        }
                        if (sprite & (0x80 >> bit)) != 0 {
                            let idx = py * WIDTH + px;
                            if self.vram[idx] != 0 {
                                self.v[0xF] = 1;
                            }
                            self.vram[idx] ^= 1;
                        }
                    }
                }
            }
            0xE000 => match nn {
                0x9E => {
                    let k = (self.v[x] & 0x0F) as usize;
                    if keys[k] {
                        self.pc = self.pc.wrapping_add(2);
                    }
                }
                0xA1 => {
                    let k = (self.v[x] & 0x0F) as usize;
                    if !keys[k] {
                        self.pc = self.pc.wrapping_add(2);
                    }
                }
                _ => {}
            },
            0xF000 => match nn {
                0x07 => self.v[x] = self.dt,
                0x0A => {
                    if let Some((idx, _)) = keys.iter().enumerate().find(|(_, &p)| p) {
                        self.v[x] = idx as u8;
                    } else {
                        self.pc = self.pc.wrapping_sub(2);
                    }
                }
                0x15 => self.dt = self.v[x],
                0x18 => self.st = self.v[x],
                0x1E => self.i = self.i.wrapping_add(u16::from(self.v[x])) & 0x0FFF,
                0x29 => self.i = 0x50 + u16::from(self.v[x] & 0x0F) * 5,
                0x33 => {
                    let val = self.v[x];
                    let base = self.i as usize;
                    if base + 2 < 4096 {
                        self.mem[base] = val / 100;
                        self.mem[base + 1] = (val / 10) % 10;
                        self.mem[base + 2] = val % 10;
                    }
                }
                0x55 => {
                    for r in 0..=x {
                        let a = (self.i as usize + r) & 0x0FFF;
                        self.mem[a] = self.v[r];
                    }
                }
                0x65 => {
                    for r in 0..=x {
                        let a = (self.i as usize + r) & 0x0FFF;
                        self.v[r] = self.mem[a];
                    }
                }
                _ => {}
            },
            _ => {}
        }
        Ok(())
    }

    pub fn step_frame(
        &mut self,
        input: CoreInput,
        fb_rgbx: &mut Vec<u32>,
        audio_stereo: &mut Vec<i16>,
    ) -> Result<(), CoreFault> {
        let keys = Self::keypad_from_input(input);
        for _ in 0..CYCLES_PER_FRAME {
            self.step_opcode(&keys)?;
        }
        if self.dt > 0 {
            self.dt -= 1;
        }
        let beep = self.st > 0;
        if self.st > 0 {
            self.st -= 1;
        }

        // Render 64x32 RGBX framebuffer (phosphor emerald / amber CRT / paper palette)
        let (bg, fg) = match self.palette_idx % 3 {
            0 => (0x000A_1612u32, 0x004A_F6A8u32), // Phosphor Emerald
            1 => (0x0016_0F08u32, 0x00FF_B642u32), // Amber Arcade CRT
            _ => (0x0010_141Fu32, 0x00E8_F1FFu32), // Crisp Mono
        };
        fb_rgbx.resize(WIDTH * HEIGHT, bg);
        for (dst, &px) in fb_rgbx.iter_mut().zip(self.vram.iter()) {
            *dst = if px != 0 { fg } else { bg };
        }

        // Synthesize 48 kHz square wave (~520 Hz) when sound timer > 0
        audio_stereo.clear();
        audio_stereo.reserve(AUDIO_SAMPLES_PER_FRAME * 2);
        const HALF_PERIOD: u32 = 46; // 48000 / (2 * 46) ≈ 521 Hz
        for _ in 0..AUDIO_SAMPLES_PER_FRAME {
            let s: i16 = if beep {
                self.audio_phase = (self.audio_phase + 1) % (HALF_PERIOD * 2);
                if self.audio_phase < HALF_PERIOD {
                    4_800
                } else {
                    -4_800
                }
            } else {
                0
            };
            audio_stereo.push(s);
            audio_stereo.push(s);
        }
        Ok(())
    }

    pub fn save_state(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + 4096 + 16 + 4 + 32 + 3 + WIDTH * HEIGHT + 4);
        out.extend_from_slice(STATE_MAGIC);
        out.extend_from_slice(&self.mem);
        out.extend_from_slice(&self.v);
        out.extend_from_slice(&self.i.to_le_bytes());
        out.extend_from_slice(&self.pc.to_le_bytes());
        for s in self.stack {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out.push(self.sp);
        out.push(self.dt);
        out.push(self.st);
        out.extend_from_slice(&self.vram);
        out.extend_from_slice(&self.rng.to_le_bytes());
        out
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), &'static str> {
        let expect = 4 + 4096 + 16 + 4 + 32 + 3 + WIDTH * HEIGHT + 4;
        if data.len() != expect || &data[0..4] != STATE_MAGIC {
            return Err("Invalid CHIP-8 save state");
        }
        let mut p = 4;
        self.mem.copy_from_slice(&data[p..p + 4096]);
        p += 4096;
        self.v.copy_from_slice(&data[p..p + 16]);
        p += 16;
        self.i = u16::from_le_bytes([data[p], data[p + 1]]);
        p += 2;
        self.pc = u16::from_le_bytes([data[p], data[p + 1]]);
        p += 2;
        for s in &mut self.stack {
            *s = u16::from_le_bytes([data[p], data[p + 1]]);
            p += 2;
        }
        self.sp = data[p];
        self.dt = data[p + 1];
        self.st = data[p + 2];
        p += 3;
        self.vram.copy_from_slice(&data[p..p + WIDTH * HEIGHT]);
        p += WIDTH * HEIGHT;
        self.rng = u32::from_le_bytes([data[p], data[p + 1], data[p + 2], data[p + 3]]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chip8_executes_sprite_draw_timer_and_save_state() {
        // Minimal valid CHIP-8 program: V0=4, V1=4, I=font(0xA), Draw 5 rows, ST=2, loop
        let rom: [u8; 14] = [
            0x60, 0x04, // LD V0, 4
            0x61, 0x04, // LD V1, 4
            0x62, 0x0A, // LD V2, 0xA
            0xF2, 0x29, // LD F, V2
            0xD0, 0x15, // DRW V0, V1, 5
            0xF0, 0x18, // LD ST, V0
            0x12, 0x0C, // JP 0x20C
        ];
        let mut c = Chip8Core::new(&rom).unwrap();
        let mut fb = Vec::new();
        let mut aud = Vec::new();
        c.step_frame(CoreInput::default(), &mut fb, &mut aud).unwrap();
        assert_eq!(fb.len(), WIDTH * HEIGHT);
        assert!(fb.iter().any(|&px| px == 0x004A_F6A8));
        assert!(aud.iter().any(|&s| s != 0)); // Buzzer produced sound!

        let snap = c.save_state();
        c.reset();
        assert!(c.vram.iter().all(|&p| p == 0));
        c.load_state(&snap).unwrap();
        assert!(c.vram.iter().any(|&p| p != 0));
    }
}
