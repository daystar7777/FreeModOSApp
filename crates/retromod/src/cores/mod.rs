//! Unified `EmuCore` trait and Phase 1 software emulator cores (`CHIP-8`, `GB/GBC`, `NES`).
//! 100% original MIT, freestanding `no_std + alloc`, zero floats in pixel rendering.

pub mod chip8;
pub mod gb;
pub mod gba;
pub mod nes;
pub mod sms;
pub mod snes;

use alloc::{boxed::Box, format, string::String, vec::Vec};

use crate::crc::SystemKind;
use crate::input::{ActionId, DipSwitches};

pub const AUDIO_RATE_HZ: u32 = 48_000;
pub const AUDIO_SAMPLES_PER_FRAME: usize = 800; // 48,000 Hz / 60 fps = 800 stereo frames

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CoreInput {
    pub actions: u32,
    pub dip: DipSwitches,
}

impl CoreInput {
    #[inline]
    pub fn pressed(self, act: ActionId) -> bool {
        (self.actions & act.bit()) != 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreFault {
    InvalidRom(&'static str),
    UnsupportedMapper(u16),
    IllegalOpcode { pc: u16, op: u8 },
}

impl CoreFault {
    pub fn error_code(&self) -> String {
        match self {
            Self::InvalidRom(_) => String::from("ROM_INVALID"),
            Self::UnsupportedMapper(m) => format!("NES_MAPPER_{m}"),
            Self::IllegalOpcode { op, .. } => format!("ILLEGAL_OP_{op:02X}"),
        }
    }

    pub fn detail(&self) -> String {
        match self {
            Self::InvalidRom(msg) => String::from(*msg),
            Self::UnsupportedMapper(m) => {
                format!("NES Mapper #{m} is not implemented in Phase 1 (supports 0/NROM, 2/UxROM, 3/CNROM)")
            }
            Self::IllegalOpcode { pc, op } => {
                format!("CPU hit unsupported opcode 0x{op:02X} at PC=0x{pc:04X}")
            }
        }
    }

    pub fn recovery_hint(&self) -> String {
        match self {
            Self::InvalidRom(_) => String::from("Press F5 to re-audit the ROM or verify its header/size."),
            Self::UnsupportedMapper(_) => String::from("Use NROM(0), UxROM(2), or CNROM(3) ROMs, or check Phase 2 roadmap."),
            Self::IllegalOpcode { .. } => String::from("Try disabling soft patches or resetting per-game settings."),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoFilter {
    Nearest,
    CrtScanline,
    LcdGrid,
}

impl VideoFilter {
    pub fn next(self) -> Self {
        match self {
            Self::Nearest => Self::CrtScanline,
            Self::CrtScanline => Self::LcdGrid,
            Self::LcdGrid => Self::Nearest,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Nearest => "Sharp Pixel",
            Self::CrtScanline => "CRT Scanlines",
            Self::LcdGrid => "LCD Grid",
        }
    }
}

pub enum ActiveCore {
    Chip8(Box<chip8::Chip8Core>),
    GameBoy(Box<gb::GbCore>),
    Nes(Box<nes::NesCore>),
    Sms(Box<sms::SmsCore>),
    Gba(Box<gba::GbaCore>),
    Snes(Box<snes::SnesCore>),
}

impl ActiveCore {
    pub fn load(system: SystemKind, rom: &[u8]) -> Result<Self, CoreFault> {
        match system {
            SystemKind::Chip8 => Ok(Self::Chip8(Box::new(chip8::Chip8Core::new(rom)?))),
            SystemKind::GameBoy => Ok(Self::GameBoy(Box::new(gb::GbCore::new(rom)?))),
            SystemKind::Nes => Ok(Self::Nes(Box::new(nes::NesCore::new(rom)?))),
            SystemKind::SmsGg => Ok(Self::Sms(Box::new(sms::SmsCore::new(rom)?))),
            SystemKind::Gba => Ok(Self::Gba(Box::new(gba::GbaCore::new(rom)?))),
            SystemKind::Snes => Ok(Self::Snes(Box::new(snes::SnesCore::new(rom)?))),
            _ => Err(CoreFault::InvalidRom("System core not available yet (Phase 3/3D)")),
        }
    }

    pub fn system(&self) -> SystemKind {
        match self {
            Self::Chip8(_) => SystemKind::Chip8,
            Self::GameBoy(_) => SystemKind::GameBoy,
            Self::Nes(_) => SystemKind::Nes,
            Self::Sms(_) => SystemKind::SmsGg,
            Self::Gba(_) => SystemKind::Gba,
            Self::Snes(_) => SystemKind::Snes,
        }
    }

    pub fn core_name(&self) -> &'static str {
        match self {
            Self::Chip8(_) => "retromod-chip8-0.3.0",
            Self::GameBoy(_) => "retromod-gb-sm83-0.3.0",
            Self::Nes(_) => "retromod-nes-6502-0.3.0",
            Self::Sms(_) => "retromod-sms-z80-0.3.0",
            Self::Gba(_) => "retromod-gba-arm7-0.3.0",
            Self::Snes(_) => "retromod-snes-65816-0.3.0",
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Chip8(_) => (chip8::WIDTH as u32, chip8::HEIGHT as u32),
            Self::GameBoy(_) => (gb::WIDTH as u32, gb::HEIGHT as u32),
            Self::Nes(_) => (nes::WIDTH as u32, nes::HEIGHT as u32),
            Self::Sms(_) => (sms::WIDTH as u32, sms::HEIGHT as u32),
            Self::Gba(_) => (gba::WIDTH as u32, gba::HEIGHT as u32),
            Self::Snes(_) => (snes::WIDTH as u32, snes::HEIGHT as u32),
        }
    }

    pub fn reset(&mut self) {
        match self {
            Self::Chip8(c) => c.reset(),
            Self::GameBoy(c) => c.reset(),
            Self::Nes(c) => c.reset(),
            Self::Sms(c) => c.reset(),
            Self::Gba(c) => c.reset(),
            Self::Snes(c) => c.reset(),
        }
    }

    pub fn step_frame(
        &mut self,
        input: CoreInput,
        fb_rgbx: &mut Vec<u32>,
        audio_stereo: &mut Vec<i16>,
    ) -> Result<(), CoreFault> {
        match self {
            Self::Chip8(c) => c.step_frame(input, fb_rgbx, audio_stereo),
            Self::GameBoy(c) => c.step_frame(input, fb_rgbx, audio_stereo),
            Self::Nes(c) => c.step_frame(input, fb_rgbx, audio_stereo),
            Self::Sms(c) => c.step_frame(input, fb_rgbx, audio_stereo),
            Self::Gba(c) => c.step_frame(input, fb_rgbx, audio_stereo),
            Self::Snes(c) => c.step_frame(input, fb_rgbx, audio_stereo),
        }
    }

    pub fn save_state(&self) -> Vec<u8> {
        match self {
            Self::Chip8(c) => c.save_state(),
            Self::GameBoy(c) => c.save_state(),
            Self::Nes(c) => c.save_state(),
            Self::Sms(c) => c.save_state(),
            Self::Gba(c) => c.save_state(),
            Self::Snes(c) => c.save_state(),
        }
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), &'static str> {
        match self {
            Self::Chip8(c) => c.load_state(data),
            Self::GameBoy(c) => c.load_state(data),
            Self::Nes(c) => c.load_state(data),
            Self::Sms(c) => c.load_state(data),
            Self::Gba(c) => c.load_state(data),
            Self::Snes(c) => c.load_state(data),
        }
    }
}
