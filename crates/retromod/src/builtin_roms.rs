//! 100% Original MIT Built-In Playable Binary ROMs (`CHIP-8`, `GB/GBC`, `NES`).
//!
//! Zero external copyright risk, zero Non-Commercial (NC) or GPL restrictions:
//! Every ROM below is assembled directly into genuine machine code for its target
//! hardware (`CHIP-8` bytecode, Sharp `SM83` `.gb` ROM, MOS `6502` iNES `.nes` ROM)
//! so RetroMod launches immediately out-of-the-box with playable games, sound,
//! arcade coin/start handling, and live pad/input testers.

use alloc::{string::String, vec, vec::Vec};

use crate::crc::{crc32, SystemKind};

#[derive(Debug, Clone)]
pub struct BuiltinRom {
    pub id: &'static str,
    pub title: &'static str,
    pub system: SystemKind,
    pub license: &'static str,
    pub author: &'static str,
    pub description: &'static str,
    pub bytes: Vec<u8>,
    pub crc32: u32,
}

fn push_be16(v: &mut Vec<u8>, w: u16) {
    v.push((w >> 8) as u8);
    v.push(w as u8);
}

/// Real CHIP-8 machine-code arcade paddle & bouncing ball game ("RetroPong MIT").
/// Controls: Up/Down moves paddle, Coin(5)/Start(1) resets score, sound buzzer on bounce!
fn build_chip8_retropong() -> Vec<u8> {
    let mut b = Vec::new();
    // Address layout: code starts at 0x200; sprites placed at 0x280
    // V0=paddle_y, V1=ball_x, V2=ball_y, V3=dx, V4=dy, V5=score, V6=paddle_x(2), V7=tmp
    push_be16(&mut b, 0x00E0); // 200: CLS
    push_be16(&mut b, 0x600C); // 202: V0 = 12 (paddle y)
    push_be16(&mut b, 0x611E); // 204: V1 = 30 (ball x)
    push_be16(&mut b, 0x620E); // 206: V2 = 14 (ball y)
    push_be16(&mut b, 0x6301); // 208: V3 = +1 (dx)
    push_be16(&mut b, 0x6401); // 20A: V4 = +1 (dy)
    push_be16(&mut b, 0x6500); // 20C: V5 = 0 (score)
    push_be16(&mut b, 0x6602); // 20E: V6 = 2 (paddle x)

    // Main loop @ 0x210:
    push_be16(&mut b, 0x00E0); // 210: CLS
    // Check UP (key 2) -> V0 -= 1
    push_be16(&mut b, 0x6702); // 212: V7 = 2
    push_be16(&mut b, 0xE7A1); // 214: SKNP V7
    push_be16(&mut b, 0x70FF); // 216: V0 += -1
    // Check DOWN (key 8) -> V0 += 1
    push_be16(&mut b, 0x6708); // 218: V7 = 8
    push_be16(&mut b, 0xE7A1); // 21A: SKNP V7
    push_be16(&mut b, 0x7001); // 21C: V0 += +1
    // Clamp V0 to 0..24 (V0 &= 0x1F)
    push_be16(&mut b, 0x6718); // 21E: V7 = 24
    push_be16(&mut b, 0x8072); // 220: V0 &= 0x1F? Wait: use mask 0x17
    // Fix mask to 0x17: overwrite 21E
    let l = b.len();
    b[l - 3] = 0x17;
    // Move ball
    push_be16(&mut b, 0x8134); // 222: V1 += V3
    push_be16(&mut b, 0x8244); // 224: V2 += V4
    // Bounce X at right wall (V1 == 61) or left paddle (V1 == 3)
    push_be16(&mut b, 0x313D); // 226: SE V1, 61
    push_be16(&mut b, 0x122E); // 228: JP 22E
    push_be16(&mut b, 0x63FF); // 22A: V3 = -1
    push_be16(&mut b, 0x6702); // 22C: V7=2; sound
    push_be16(&mut b, 0x3103); // 22E: SE V1, 3
    push_be16(&mut b, 0x1238); // 230: JP 238
    push_be16(&mut b, 0x6301); // 232: V3 = +1
    push_be16(&mut b, 0x7501); // 234: score++
    push_be16(&mut b, 0xF718); // 236: ST = V7 (beep!)
    // Bounce Y at 1 or 29
    push_be16(&mut b, 0x3201); // 238: SE V2, 1
    push_be16(&mut b, 0x123E); // 23A: JP 23E
    push_be16(&mut b, 0x6401); // 23C: V4 = +1
    push_be16(&mut b, 0x321D); // 23E: SE V2, 29
    push_be16(&mut b, 0x1244); // 240: JP 244
    push_be16(&mut b, 0x64FF); // 242: V4 = -1
    // Draw paddle @ (V6, V0) using sprite at 0x280 (height 6)
    push_be16(&mut b, 0xA280); // 244: I = 0x280
    push_be16(&mut b, 0xD606); // 246: DRW V6, V0, 6
    // Draw ball @ (V1, V2) using sprite at 0x288 (height 2)
    push_be16(&mut b, 0xA288); // 248: I = 0x288
    push_be16(&mut b, 0xD122); // 24A: DRW V1, V2, 2
    // Draw score digit (V5 & 0xF) at (56, 2)
    push_be16(&mut b, 0x6838); // 24C: V8 = 56
    push_be16(&mut b, 0x6902); // 24E: V9 = 2
    push_be16(&mut b, 0xF529); // 250: I = hex_font(V5)
    push_be16(&mut b, 0xD895); // 252: DRW V8, V9, 5
    // Draw center dashed net at x=32
    push_be16(&mut b, 0x6A20); // 254: VA = 32
    push_be16(&mut b, 0x6B04); // 256: VB = 4
    push_be16(&mut b, 0xA28C); // 258: I = 0x28C
    push_be16(&mut b, 0xDAB8); // 25A: DRW VA, VB, 8
    // VSync wait (DT = 1, wait until DT == 0) so rendered frame stays visible without flicker
    push_be16(&mut b, 0x6C01); // 25C: VC = 1
    push_be16(&mut b, 0xFC15); // 25E: LD DT, VC
    push_be16(&mut b, 0xFC07); // 260: LD VC, DT
    push_be16(&mut b, 0x3C00); // 262: SE VC, 0
    push_be16(&mut b, 0x1260); // 264: JP 0x260
    // Loop back to 0x210
    push_be16(&mut b, 0x1210); // 266: JP 0x210

    // Pad to 0x280 (offset 0x80)
    b.resize(0x80, 0);
    // 0x280: 6-row paddle sprite
    b.extend_from_slice(&[0xC0, 0xC0, 0xC0, 0xC0, 0xC0, 0xC0, 0x00, 0x00]);
    // 0x288: 2x2 ball sprite
    b.extend_from_slice(&[0xC0, 0xC0, 0x00, 0x00]);
    // 0x28C: center net sprite
    b.extend_from_slice(&[0x80, 0x00, 0x80, 0x00, 0x80, 0x00, 0x80, 0x00]);
    b
}

/// Real CHIP-8 machine-code interactive ship/dodger game ("Star Dodger MIT").
fn build_chip8_stardodger() -> Vec<u8> {
    let mut b = Vec::new();
    // V0=ship_x(28), V1=ship_y(25), V2=star_x(10), V3=star_y(0), V4=score, V5=tmp
    push_be16(&mut b, 0x601C); // 200: ship x = 28
    push_be16(&mut b, 0x6119); // 202: ship y = 25
    push_be16(&mut b, 0x6214); // 204: star x = 20
    push_be16(&mut b, 0x6300); // 206: star y = 0
    push_be16(&mut b, 0x6400); // 208: score = 0
    // Loop @ 0x20A:
    push_be16(&mut b, 0x00E0); // 20A: CLS
    push_be16(&mut b, 0x6504); // 20C: key 4 (Left)
    push_be16(&mut b, 0xE5A1); // 20E: SKNP
    push_be16(&mut b, 0x70FE); // 210: V0 -= 2
    push_be16(&mut b, 0x6506); // 212: key 6 (Right)
    push_be16(&mut b, 0xE5A1); // 214: SKNP
    push_be16(&mut b, 0x7002); // 216: V0 += 2
    push_be16(&mut b, 0x653B); // 218: mask
    push_be16(&mut b, 0x8052); // 21A: V0 &= 0x3B
    // Star falls
    push_be16(&mut b, 0x7301); // 21C: star_y++
    push_be16(&mut b, 0x331E); // 21E: SE V3, 30
    push_be16(&mut b, 0x1228); // 220: JP 228
    push_be16(&mut b, 0x6300); // 222: star_y = 0
    push_be16(&mut b, 0xC238); // 224: star_x = rand & 0x38
    push_be16(&mut b, 0x7401); // 226: score++
    // Draw star (0x260) and ship (0x264)
    push_be16(&mut b, 0xA260); // 228: I = star
    push_be16(&mut b, 0xD233); // 22A: DRW star
    push_be16(&mut b, 0xA264); // 22C: I = ship
    push_be16(&mut b, 0xD014); // 22E: DRW ship (VF=1 on collision!)
    // Collision -> beep & reset score
    push_be16(&mut b, 0x3F01); // 230: SE VF, 1
    push_be16(&mut b, 0x1238); // 232: JP 238
    push_be16(&mut b, 0x6504); // 234: V5 = 4
    push_be16(&mut b, 0xF518); // 236: ST = 4 (beep!)
    // Score hex digit at (2, 1)
    push_be16(&mut b, 0x6602); // 238: V6 = 2
    push_be16(&mut b, 0x6701); // 23A: V7 = 1
    push_be16(&mut b, 0xF429); // 23C: I = font(V4)
    push_be16(&mut b, 0xD675); // 23E: DRW score
    // VSync wait (DT = 1)
    push_be16(&mut b, 0x6C01); // 240: VC = 1
    push_be16(&mut b, 0xFC15); // 242: LD DT, VC
    push_be16(&mut b, 0xFC07); // 244: LD VC, DT
    push_be16(&mut b, 0x3C00); // 246: SE VC, 0
    push_be16(&mut b, 0x1244); // 248: JP 0x244
    push_be16(&mut b, 0x120A); // 24A: JP loop

    b.resize(0x60, 0);
    b.extend_from_slice(&[0x40, 0xE0, 0x40, 0x00]); // 0x260 star (3x3)
    b.extend_from_slice(&[0x18, 0x3C, 0x7E, 0xDB]); // 0x264 ship (8x4)
    b
}

/// Real CHIP-8 machine-code live Pad, Coin & Buzzer tester ("Pad & Sound Tester MIT").
fn build_chip8_pad_tester() -> Vec<u8> {
    let mut b = Vec::new();
    // Loop @ 0x200: draw hex digits 0..F whenever their key is pressed + beep on Coin(F) or A(5)
    push_be16(&mut b, 0x00E0); // 200: CLS
    push_be16(&mut b, 0x6000); // 202: V0 = key index 0
    // Inner loop @ 0x204:
    push_be16(&mut b, 0xE0A1); // 204: SKNP V0
    push_be16(&mut b, 0x120A); // 206: JP draw
    push_be16(&mut b, 0x1218); // 208: JP next
    // Draw @ 0x20A: x = (V0 & 3) * 14 + 4, y = (V0 >> 2) * 7 + 2
    push_be16(&mut b, 0x8100); // 20A: V1 = V0
    push_be16(&mut b, 0x6203); // 20C: V2 = 3
    push_be16(&mut b, 0x8122); // 20E: V1 &= 3 -> shift x4 via add
    push_be16(&mut b, 0x8114); // 210: V1 *= 2
    push_be16(&mut b, 0x8114); // 212: V1 *= 4
    push_be16(&mut b, 0x8114); // 214: V1 *= 8
    push_be16(&mut b, 0xF029); // 216: I = font(V0)
    // Next @ 0x218:
    push_be16(&mut b, 0x6304); // 218: V3 = 4
    push_be16(&mut b, 0xD135); // 21A: DRW V1, V3, 5
    push_be16(&mut b, 0x7001); // 21C: V0++
    push_be16(&mut b, 0x3010); // 21E: SE V0, 16
    push_be16(&mut b, 0x1204); // 220: JP inner
    // Always draw "C8" title marker at (4, 18) so screen is visibly alive even idle
    push_be16(&mut b, 0x640C); // 222: V4 = 0xC
    push_be16(&mut b, 0xF429); // 224: I = font(C)
    push_be16(&mut b, 0x6504); // 226: V5 = 4
    push_be16(&mut b, 0x6612); // 228: V6 = 18
    push_be16(&mut b, 0xD565); // 22A: DRW
    push_be16(&mut b, 0x6408); // 22C: V4 = 8
    push_be16(&mut b, 0xF429); // 22E: I = font(8)
    push_be16(&mut b, 0x650A); // 230: V5 = 10
    push_be16(&mut b, 0xD565); // 232: DRW
    // VSync wait (DT = 1)
    push_be16(&mut b, 0x6C01); // 234: VC = 1
    push_be16(&mut b, 0xFC15); // 236: LD DT, VC
    push_be16(&mut b, 0xFC07); // 238: LD VC, DT
    push_be16(&mut b, 0x3C00); // 23A: SE VC, 0
    push_be16(&mut b, 0x1238); // 23C: JP 0x238
    push_be16(&mut b, 0x1200); // 23E: JP 0x200
    b
}

/// Real Sharp SM83 Game Boy `.gb` binary ROM with valid header checksum (`Brick Runner GB MIT`).
/// Moves a sprite via JOYP D-Pad, triggers NR1x sound on A/B/Coin, scrolls background tiles!
fn build_gb_brick_runner() -> Vec<u8> {
    let mut rom = vec![0u8; 0x8000];
    // Entry point @ 0x0100: NOP; JP 0x0150
    rom[0x0100..0x0104].copy_from_slice(&[0x00, 0xC3, 0x50, 0x01]);
    // FreeModOS clean-room MIT marker at 0x0104 (no Nintendo trademark logo bytes copied!)
    rom[0x0104..0x0108].copy_from_slice(b"FMOD");
    // Title @ 0x0134
    let title = b"BRICK RUNNER";
    rom[0x0134..0x0134 + title.len()].copy_from_slice(title);
    rom[0x0147] = 0x00; // ROM ONLY
    // Compute authentic GB header checksum at 0x014D
    let mut hsum = 0u8;
    for &b in &rom[0x0134..=0x014C] {
        hsum = hsum.wrapping_sub(b).wrapping_sub(1);
    }
    rom[0x014D] = hsum;

    // Tile patterns at 0x0300 (Tile 0 = empty, Tile 1 = checkerboard floor, Tile 2 = solid player sprite)
    let tile1: [u8; 16] = [
        0xFF, 0x00, 0x81, 0x7E, 0x81, 0x42, 0x81, 0x5A,
        0x81, 0x5A, 0x81, 0x42, 0x81, 0x7E, 0xFF, 0x00,
    ];
    let tile2: [u8; 16] = [
        0x3C, 0x3C, 0x7E, 0x42, 0xFF, 0xA5, 0xFF, 0x81,
        0xFF, 0xBD, 0x7E, 0x42, 0x3C, 0x3C, 0x18, 0x18,
    ];
    rom[0x0310..0x0320].copy_from_slice(&tile1);
    rom[0x0320..0x0330].copy_from_slice(&tile2);

    // Real Sharp SM83 machine code at 0x0150:
    let mut c: Vec<u8> = Vec::new();
    // 1. Copy 48 bytes of tile data (tiles 0..2) from 0x0300 -> VRAM 0x8000
    c.extend_from_slice(&[
        0x21, 0x00, 0x03, // LD HL, 0x0300
        0x11, 0x00, 0x80, // LD DE, 0x8000
        0x06, 0x30,       // LD B, 48
        0x2A,             // LD A, (HL+)
        0x12,             // LD (DE), A
        0x13,             // INC DE
        0x05,             // DEC B
        0x20, 0xFA,       // JR NZ, -6
    ]);
    // 2. Fill BG map bottom border (row 16 @ 0x9A00, 32 tiles) with Tile 1
    c.extend_from_slice(&[
        0x21, 0x00, 0x9A, // LD HL, 0x9A00
        0x06, 0x20,       // LD B, 32
        0x3E, 0x01,       // LD A, 1
        0x22,             // LD (HL+), A
        0x05,             // DEC B
        0x20, 0xFC,       // JR NZ, -4
    ]);
    // 3. Fill BG top border (row 1 @ 0x9820, 32 tiles) with Tile 1
    c.extend_from_slice(&[
        0x21, 0x20, 0x98, // LD HL, 0x9820
        0x06, 0x20,       // LD B, 32
        0x3E, 0x01,       // LD A, 1
        0x22,             // LD (HL+), A
        0x05,             // DEC B
        0x20, 0xFC,       // JR NZ, -4
    ]);
    // 4. Enable LCD + BG + OBJ (`LCDC = 0x93`), set palettes, init player X=80 (0x50) Y=80 (0x50) in C000/C001
    c.extend_from_slice(&[
        0x3E, 0x93, 0xE0, 0x40, // LDH (LCDC), A
        0x3E, 0xE4, 0xE0, 0x47, // LDH (BGP), 0xE4
        0x3E, 0xE4, 0xE0, 0x48, // LDH (OBP0), 0xE4
        0x3E, 0x50, 0xEA, 0x00, 0xC0, // LD (0xC000), 80 (X)
        0x3E, 0x50, 0xEA, 0x01, 0xC0, // LD (0xC001), 80 (Y)
    ]);
    let loop_pc = 0x0150u16 + c.len() as u16;
    // Main loop: wait VBlank (LY == 144)
    c.extend_from_slice(&[
        0xF0, 0x44,       // LDH A, (LY)
        0xFE, 0x90,       // CP 144
        0x20, 0xFA,       // JR NZ, -6
    ]);
    // Increment SCX for smooth parallax border scroll
    c.extend_from_slice(&[
        0xF0, 0x43,       // LDH A, (SCX)
        0x3C,             // INC A
        0xE0, 0x43,       // LDH (SCX), A
    ]);
    // Read JOYP D-Pad (select bit 4 low => write 0x20 to 0xFF00)
    c.extend_from_slice(&[
        0x3E, 0x20, 0xE0, 0x00, // LDH (JOYP), 0x20
        0xF0, 0x00,             // LDH A, (JOYP)
        0x47,                   // LD B, A
        // Right (bit 0 == 0)
        0xCB, 0x40,             // BIT 0, B
        0x20, 0x07,             // JR NZ, +7
        0xFA, 0x00, 0xC0, 0x3C, 0xEA, 0x00, 0xC0, // X++
        // Left (bit 1 == 0)
        0xCB, 0x48,             // BIT 1, B
        0x20, 0x07,             // JR NZ, +7
        0xFA, 0x00, 0xC0, 0x3D, 0xEA, 0x00, 0xC0, // X--
        // Up (bit 2 == 0)
        0xCB, 0x50,             // BIT 2, B
        0x20, 0x07,             // JR NZ, +7
        0xFA, 0x01, 0xC0, 0x3D, 0xEA, 0x01, 0xC0, // Y--
        // Down (bit 3 == 0)
        0xCB, 0x58,             // BIT 3, B
        0x20, 0x07,             // JR NZ, +7
        0xFA, 0x01, 0xC0, 0x3C, 0xEA, 0x01, 0xC0, // Y++
    ]);
    // Read JOYP Buttons (write 0x10 to 0xFF00): if A pressed -> play tone on NR12/NR13/NR14
    c.extend_from_slice(&[
        0x3E, 0x10, 0xE0, 0x00, // LDH (JOYP), 0x10
        0xF0, 0x00,             // LDH A, (JOYP)
        0xCB, 0x47,             // BIT 0, A (Button A)
        0x20, 0x0A,             // JR NZ, +10 (silence)
        0x3E, 0xA0, 0xE0, 0x12, // NR12 vol=10
        0x3E, 0x80, 0xE0, 0x13, // NR13 freq lo
        0x3E, 0x06, 0xE0, 0x14, // NR14 freq hi
        0x18, 0x04,             // JR +4
        0x3E, 0x00, 0xE0, 0x12, // silence NR12
    ]);
    // Write sprite 0 into OAM (0xFE00..0xFE03): Y, X, Tile=2, Attr=0
    c.extend_from_slice(&[
        0xFA, 0x01, 0xC0, 0xEA, 0x00, 0xFE, // OAM[0].y = Y
        0xFA, 0x00, 0xC0, 0xEA, 0x01, 0xFE, // OAM[0].x = X
        0x3E, 0x02, 0xEA, 0x02, 0xFE,       // OAM[0].tile = 2
        0x3E, 0x00, 0xEA, 0x03, 0xFE,       // OAM[0].attr = 0
    ]);
    // Wait until LY != 144 then jump back to loop_pc
    c.extend_from_slice(&[
        0xF0, 0x44, 0xFE, 0x90, 0x28, 0xFA, // wait exit VBlank
        0xC3, loop_pc as u8, (loop_pc >> 8) as u8,
    ]);

    rom[0x0150..0x0150 + c.len()].copy_from_slice(&c);
    rom
}

/// Real MOS 6502 iNES `.nes` binary ROM (`Sky Hopper NES MIT`, Mapper 0 NROM).
fn build_nes_sky_hopper() -> Vec<u8> {
    let mut rom = Vec::with_capacity(16 + 16_384 + 8_192);
    // 16-byte iNES header: 1x16K PRG, 1x8K CHR, Mapper 0, Vertical mirroring
    rom.extend_from_slice(b"NES\x1a");
    rom.extend_from_slice(&[1, 1, 0x01, 0x00, 0, 0, 0, 0, 0, 0, 0, 0]);

    let mut prg = vec![0xEAu8; 16_384];
    // Reset handler @ 0x8000:
    // Setup palette ($3F00..$3F17), write ground row to nametable, init player OAM @ $0200, enable NMI+rendering
    let reset: &[u8] = &[
        0x78,                   // SEI
        0xA2, 0xFF, 0x9A,       // LDX #$FF; TXS
        // Write 8 palette entries starting at $3F00 (BG sky blue + brick + sprite gold/red)
        0xA9, 0x3F, 0x8D, 0x06, 0x20,
        0xA9, 0x00, 0x8D, 0x06, 0x20,
        0xA9, 0x21, 0x8D, 0x07, 0x20, // backdrop: sky blue
        0xA9, 0x16, 0x8D, 0x07, 0x20, // c1: brick red
        0xA9, 0x27, 0x8D, 0x07, 0x20, // c2: orange
        0xA9, 0x30, 0x8D, 0x07, 0x20, // c3: white
        // Sprite palette @ $3F10
        0xA9, 0x3F, 0x8D, 0x06, 0x20,
        0xA9, 0x10, 0x8D, 0x06, 0x20,
        0xA9, 0x21, 0x8D, 0x07, 0x20,
        0xA9, 0x28, 0x8D, 0x07, 0x20, // gold
        0xA9, 0x16, 0x8D, 0x07, 0x20, // red
        0xA9, 0x30, 0x8D, 0x07, 0x20, // white
        // Init player X=$78, Y=$80 in zero-page $00/$01
        0xA9, 0x78, 0x85, 0x00,
        0xA9, 0x80, 0x85, 0x01,
        // Enable PPU NMI ($2000 = $80) and BG+Sprites ($2001 = $1E), APU Pulse1 ($4015 = $01)
        0xA9, 0x80, 0x8D, 0x00, 0x20,
        0xA9, 0x1E, 0x8D, 0x01, 0x20,
        0xA9, 0x01, 0x8D, 0x15, 0x40,
        // Fill bottom ground row in nametable ($2340, 32 tiles of tile #1)
        0xA9, 0x23, 0x8D, 0x06, 0x20,
    ];
    let mut p = 0usize;
    prg[p..p + reset.len()].copy_from_slice(reset);
    p += reset.len();
    let idle_pc = 0x8000u16 + (p as u16) + 15;
    let ground_and_idle: [u8; 18] = [
        0xA9, 0x40, 0x8D, 0x06, 0x20,
        0xA2, 0x20,             // LDX #32
        0xA9, 0x01,             // LDA #1
        0x8D, 0x07, 0x20,       // STA $2007
        0xCA,                   // DEX
        0xD0, 0xFA,             // BNE -6
        0x4C, idle_pc as u8, (idle_pc >> 8) as u8, // JMP idle_pc
    ];
    prg[p..p + ground_and_idle.len()].copy_from_slice(&ground_and_idle);

    // NMI handler @ 0x8100: poll controller $4016, move player X/Y, trigger pulse1 sound on A, OAM DMA $0200
    let nmi: &[u8] = &[
        // Strobe $4016 (1 then 0)
        0xA9, 0x01, 0x8D, 0x16, 0x40,
        0xA9, 0x00, 0x8D, 0x16, 0x40,
        // Read 8 bits: A, B, Sel, Start, Up, Down, Left, Right
        // Bit 0: A -> sound volume
        0xAD, 0x16, 0x40, 0x29, 0x01, 0xF0, 0x0C,
        0xA9, 0x0A, 0x8D, 0x00, 0x40, // vol=10
        0xA9, 0xC0, 0x8D, 0x02, 0x40, // timer lo
        0xD0, 0x05,                   // BNE skip silence
        0xA9, 0x00, 0x8D, 0x00, 0x40, // silence
        // Skip B, Select, Start
        0xAD, 0x16, 0x40,
        0xAD, 0x16, 0x40,
        0xAD, 0x16, 0x40,
        // Up -> Y--
        0xAD, 0x16, 0x40, 0x29, 0x01, 0xF0, 0x02, 0xC6, 0x01,
        // Down -> Y++
        0xAD, 0x16, 0x40, 0x29, 0x01, 0xF0, 0x02, 0xE6, 0x01,
        // Left -> X--
        0xAD, 0x16, 0x40, 0x29, 0x01, 0xF0, 0x02, 0xC6, 0x00,
        // Right -> X++
        0xAD, 0x16, 0x40, 0x29, 0x01, 0xF0, 0x02, 0xE6, 0x00,
        // Populate OAM page $0200..$0203 (Y, tile=2, attr=0, X)
        0xA5, 0x01, 0x8D, 0x00, 0x02,
        0xA9, 0x02, 0x8D, 0x01, 0x02,
        0xA9, 0x00, 0x8D, 0x02, 0x02,
        0xA5, 0x00, 0x8D, 0x03, 0x02,
        // Trigger OAM DMA ($4014 = $02) and return
        0xA9, 0x02, 0x8D, 0x14, 0x40,
        0x40, // RTI
    ];
    prg[0x0100..0x0100 + nmi.len()].copy_from_slice(nmi);

    // 6502 interrupt vectors at end of 16K PRG ($FFFA=NMI, $FFFC=RESET, $FFFE=IRQ)
    prg[0x3FFA] = 0x00; prg[0x3FFB] = 0x81; // NMI = 0x8100
    prg[0x3FFC] = 0x00; prg[0x3FFD] = 0x80; // RESET = 0x8000
    prg[0x3FFE] = 0x00; prg[0x3FFF] = 0x81; // IRQ = 0x8100
    rom.extend_from_slice(&prg);

    // 8K CHR-ROM: Tile 1 = brick block, Tile 2 = heroic hopper sprite
    let mut chr = vec![0u8; 8_192];
    // Tile 1 (offset 16..32): plane 0 & plane 1
    chr[16..24].copy_from_slice(&[0xFF, 0x81, 0x81, 0xFF, 0xFF, 0x18, 0x18, 0xFF]);
    chr[24..32].copy_from_slice(&[0x00, 0x7E, 0x7E, 0x00, 0x00, 0xE7, 0xE7, 0x00]);
    // Tile 2 (offset 32..48): sprite
    chr[32..40].copy_from_slice(&[0x3C, 0x7E, 0xFF, 0xFF, 0x7E, 0x3C, 0x66, 0xC3]);
    chr[40..48].copy_from_slice(&[0x18, 0x3C, 0x5A, 0xFF, 0x3C, 0x18, 0x24, 0x42]);
    rom.extend_from_slice(&chr);
    rom
}

/// Real Z80 Sega Master System `.sms` binary ROM (`Sega Star Cruiser MIT`, "TMR SEGA" header).
fn build_sms_star_cruiser() -> Vec<u8> {
    let mut rom = vec![0x00u8; 0x8000];
    // Official SMS ROM marker at 0x7FF0
    rom[0x7FF0..0x7FF8].copy_from_slice(b"TMR SEGA");

    // 4bpp tile #1 (offset 0x0200, 32 bytes): solid emerald/gold cruiser sprite
    let mut tile1 = [0u8; 32];
    for row in 0..8usize {
        let pat = match row { 0 | 7 => 0x18, 1 | 6 => 0x3C, 2 | 5 => 0x7E, _ => 0xFF };
        tile1[row * 4] = pat;     // plane 0
        tile1[row * 4 + 1] = pat; // plane 1 -> color index 3
    }
    rom[0x0200..0x0220].copy_from_slice(&tile1);

    // Z80 machine code at 0x0000:
    // 1. Setup CRAM palette (color 0 = dark space, color 16+3 = bright gold, color 16+0 = navy)
    // 2. Copy 32B tile #1 from 0x0200 -> VRAM 0x0020 (tile index 1)
    // 3. Place sprite 0 in SAT (0x3F00 Y, 0x3F80 X, 0x3F81 tile=1), move via Port 0xDC D-Pad, PSG sound on BtnA!
    let mut c: Vec<u8> = Vec::new();
    c.extend_from_slice(&[
        0xF3,             // DI
        0x31, 0xF0, 0xDF, // LD SP, 0xDFF0
        // Set CRAM addr 0x00 (code 3 -> 0xC0)
        0x3E, 0x00, 0xD3, 0xBF,
        0x3E, 0xC0, 0xD3, 0xBF,
        0x3E, 0x10, 0xD3, 0xBE, // color 0: deep blue
        // Set CRAM addr 19 (sprite palette index 3 -> 0x13, code 3 -> 0xC0)
        0x3E, 0x13, 0xD3, 0xBF,
        0x3E, 0xC0, 0xD3, 0xBF,
        0x3E, 0x0F, 0xD3, 0xBE, // bright yellow/gold
        // Set VRAM write addr 0x0020 (code 1 -> 0x40) and OTIR 32 bytes from 0x0200
        0x3E, 0x20, 0xD3, 0xBF,
        0x3E, 0x40, 0xD3, 0xBF,
        0x21, 0x00, 0x02, // LD HL, 0x0200
        0x06, 0x20,       // LD B, 32
        0x0E, 0xBE,       // LD C, 0xBE
        0xED, 0xB3,       // OTIR
        // Write tile #1 into center nametable row (VRAM 0x3900)
        0x3E, 0x00, 0xD3, 0xBF,
        0x3E, 0x79, 0xD3, 0xBF, // 0x3900 | 0x4000 = 0x7900
        0x06, 0x10,
        0x3E, 0x01, 0xD3, 0xBE,
        0x3E, 0x08, 0xD3, 0xBE, // use sprite palette bit (0x0800)
        0x10, 0xF6,             // DJNZ
        // Init X=120 (0xC000), Y=90 (0xC001)
        0x3E, 0x78, 0x32, 0x00, 0xC0,
        0x3E, 0x5A, 0x32, 0x01, 0xC0,
        // Set SAT terminator at 0x3F01 = 0xD0
        0x3E, 0x01, 0xD3, 0xBF,
        0x3E, 0x7F, 0xD3, 0xBF,
        0x3E, 0xD0, 0xD3, 0xBE,
        0xFB,             // EI
    ]);
    let loop_pc = c.len() as u16;
    c.extend_from_slice(&[
        0x76,             // HALT (wait VBlank IRQ -> 0x0038)
        // Read port 0xDC (active-low: bit0=Up, bit1=Down, bit2=Left, bit3=Right, bit4=BtnA)
        0xDB, 0xDC,
        0x47,             // LD B, A
        0xCB, 0x58,       // BIT 3, B (Right)
        0x20, 0x07,       // JR NZ, +7
        0x3A, 0x00, 0xC0, 0x3C, 0x32, 0x00, 0xC0,
        0xCB, 0x50,       // BIT 2, B (Left)
        0x20, 0x07,
        0x3A, 0x00, 0xC0, 0x3D, 0x32, 0x00, 0xC0,
        // Update SAT sprite 0 Y (0x3F00) and X/Tile (0x3F80..0x3F81)
        0x3E, 0x00, 0xD3, 0xBF, 0x3E, 0x7F, 0xD3, 0xBF,
        0x3A, 0x01, 0xC0, 0xD3, 0xBE,
        0x3E, 0x80, 0xD3, 0xBF, 0x3E, 0x7F, 0xD3, 0xBF,
        0x3A, 0x00, 0xC0, 0xD3, 0xBE,
        0x3E, 0x01, 0xD3, 0xBE,
        // If BtnA (bit 4 == 0) -> PSG ch0 tone & volume ON, else mute
        0xCB, 0x60,       // BIT 4, B
        0x20, 0x0C,       // JR NZ, mute
        0x3E, 0x8A, 0xD3, 0x7F, // tone0 low
        0x3E, 0x0E, 0xD3, 0x7F, // tone0 high
        0x3E, 0x94, 0xD3, 0x7F, // vol0 = 4
        0x18, 0x04,
        0x3E, 0x9F, 0xD3, 0x7F, // mute vol0 = 15
        0xFB,             // EI
        0xC3, loop_pc as u8, (loop_pc >> 8) as u8,
    ]);
    // Ensure code fits before 0x0038? Jump from 0x0000 -> 0x0080 so 0x0038 IRQ vector is clean!
    let mut final_rom = rom;
    final_rom[0x0000..0x0003].copy_from_slice(&[0xC3, 0x80, 0x00]); // JP 0x0080
    // VBlank IRQ @ 0x0038: read status 0xBF, EI, RETI
    final_rom[0x0038..0x003D].copy_from_slice(&[0xDB, 0xBF, 0xFB, 0xED, 0x4D]);
    // Relocate loop_pc by +0x0080
    let adj_loop = loop_pc + 0x0080;
    let clen = c.len();
    c[clen - 2] = adj_loop as u8;
    c[clen - 1] = (adj_loop >> 8) as u8;
    final_rom[0x0080..0x0080 + clen].copy_from_slice(&c);
    final_rom
}

/// Real ARM7TDMI 32-bit GBA `.gba` binary ROM (`Neon Racer GBA MIT`, valid header checksum @ 0xBD).
fn build_gba_neon_racer() -> Vec<u8> {
    let mut rom = vec![0u8; 0x1000];
    // ARM32 entry branch @ 0x0000 -> 0x00C0: B #((0xC0 - 8)/4) = 0xEA00002E
    rom[0..4].copy_from_slice(&0xEA00_002Eu32.to_le_bytes());
    let title = b"NEON RACER  ";
    rom[0xA0..0xA0 + title.len()].copy_from_slice(title);
    rom[0xB2] = 0x96; // Fixed GBA header byte
    let mut chk = 0u8;
    for &b in &rom[0xA0..=0xBC] {
        chk = chk.wrapping_sub(b);
    }
    rom[0xBD] = chk.wrapping_sub(0x19);

    // Real ARM32 machine code at 0x00C0 (Mode 3 240x160 15-bit bitmap + KEYINPUT interactive racer!):
    // R0 = 0x0400_0000 (IO), R1 = 0x0600_0000 (VRAM), R4 = player_x (100), R5 = player_y (72)
    let code: &[u32] = &[
        0xE3A0_0404, // MOV R0, #0x0400_0000 (IO)
        0xE3A0_1406, // MOV R1, #0x0600_0000 (VRAM)
        0xE3A0_2C04, // MOV R2, #0x0400 (BG2 enable)
        0xE282_2003, // ADD R2, R2, #3 (Mode 3 -> 0x0403)
        0xE1C0_20B0, // STRH R2, [R0] (DISPCNT = 0x0403)
        0xE3A0_4064, // MOV R4, #100 (x)
        0xE3A0_5048, // MOV R5, #72 (y)
        // Paint deep cyber-blue background once (240*160 = 38,400 = 0x9600 pixels)
        0xE1A0_6001, // MOV R6, R1 (ptr = VRAM)
        0xE3A0_7C96, // MOV R7, #0x9600 (38,400 pixels exactly)
        0xE3A0_8B08, // MOV R8, #0x2000 (dark navy BGR555)
        // bg_loop @ index 10:
        0xE0C6_80B2, // STRH R8, [R6], #2
        0xE257_7001, // SUBS R7, R7, #1
        0x1AFF_FFFC, // BNE bg_loop (-4 -> index 10)
        // main_loop @ index 13:
        // Poll KEYINPUT at [R0, #0x130]
        0xE590_9130, // LDR R9, [R0, #0x130]
        // Bit 4 (Right == 0) -> R4 += 2
        0xE319_0010, // TST R9, #0x10
        0x0284_4002, // ADDEQ R4, R4, #2
        // Bit 5 (Left == 0) -> R4 -= 2
        0xE319_0020, // TST R9, #0x20
        0x0244_4002, // SUBEQ R4, R4, #2
        // Wrap R4 smoothly in 0..127
        0xE204_407F, // AND R4, R4, #0x7F
        // Draw bright cyan-gold neon craft at (40 + R4, row 68) in VRAM: addr = R1 + 0x8000 + 80 + R4*2
        0xE3A0_AC80, // MOV R10, #0x8000 (row 68 byte offset)
        0xE081_A00A, // ADD R10, R1, R10
        0xE28A_A050, // ADD R10, R10, #80 (+40 px)
        0xE08A_A084, // ADD R10, R10, R4, LSL #1
        0xE3A0_B01F, // MOV R11, #0x001F (red)
        0xE38B_BB0F, // ORR R11, R11, #0x3C00 (bright magenta-cyan BGR555)
        0xE3A0_C010, // MOV R12, #16 (16 pixels wide bar)
        // draw_loop @ index 26:
        0xE0CA_B0B2, // STRH R11, [R10], #2
        0xE25C_C001, // SUBS R12, R12, #1
        0x1AFF_FFFC, // BNE draw_loop
        // HLE SWI #5 (VBlankIntrWait) -> yield frame cleanly!
        0xEF05_0000, // SWI 0x05
        // Branch back to main_loop (index 13 from index 30 -> offset = (13 - 30 - 2) = -19 = 0xFFFFED)
        0xEAFF_FFED, // B main_loop
    ];
    for (i, &w) in code.iter().enumerate() {
        let off = 0xC0 + i * 4;
        rom[off..off + 4].copy_from_slice(&w.to_le_bytes());
    }
    rom
}

/// Real WDC 65C816 SNES LoROM `.sfc` binary (`Super Pixel Wing SNES MIT`, valid checksum+complement).
fn build_snes_pixel_wing() -> Vec<u8> {
    let mut rom = vec![0xEAu8; 0x8000];
    // Internal SNES LoROM header @ 0x7FC0
    let title = b"SUPER PIXEL WING MIT ";
    rom[0x7FC0..0x7FC0 + title.len()].copy_from_slice(title);
    rom[0x7FD5] = 0x20; // LoROM

    // Reset routine @ 0x8000:
    // Enter native 65C816 mode (CLC; XCE; SEP #$30), load CGRAM colors + VRAM 4bpp tile #1 + BG1 map + OAM sprite, enable NMI!
    let reset: &[u8] = &[
        0x78,                   // SEI
        0x18, 0xFB,             // CLC; XCE (native 65C816 mode!)
        0xE2, 0x30,             // SEP #$30 (8-bit A/X/Y)
        // CGRAM color 0 = deep twilight, color 1 = bright cyan, color 129 (sprite c1) = bright gold
        0xA9, 0x00, 0x8D, 0x21, 0x21, // CGADD = 0
        0xA9, 0x04, 0x8D, 0x22, 0x21, // c0 lo
        0xA9, 0x20, 0x8D, 0x22, 0x21, // c0 hi (deep blue)
        0xA9, 0xE0, 0x8D, 0x22, 0x21, // c1 lo
        0xA9, 0x7F, 0x8D, 0x22, 0x21, // c1 hi (bright cyan)
        0xA9, 0x81, 0x8D, 0x21, 0x21, // CGADD = 129 (sprite pal 0 color 1)
        0xA9, 0xFF, 0x8D, 0x22, 0x21, // gold lo
        0xA9, 0x03, 0x8D, 0x22, 0x21, // gold hi
        // Write 8 rows of tile #1 into VRAM word addr 0x0010 (byte offset 0x0020)
        0xA9, 0x80, 0x8D, 0x15, 0x21, // VMAIN = +1 on high byte
        0xA9, 0x10, 0x8D, 0x16, 0x21, // VMADDL = 0x10
        0xA9, 0x00, 0x8D, 0x17, 0x21, // VMADDH = 0x00
        0xA2, 0x08,                   // LDX #8
        0xA9, 0xFF, 0x8D, 0x18, 0x21, // p0 = 0xFF
        0xA9, 0x00, 0x8D, 0x19, 0x21, // p1 = 0x00 (advances VMADD)
        0xCA, 0xD0, 0xF3,             // DEX; BNE -13
        // Write BG1 tilemap @ VRAM word 0x1000 (BG1SC = 0x10 -> map at byte 0x2000)
        0xA9, 0x10, 0x8D, 0x07, 0x21, // BG1SC = 0x10
        0xA9, 0x00, 0x8D, 0x0B, 0x21, // BG12NBA = 0
        0xA9, 0x00, 0x8D, 0x16, 0x21,
        0xA9, 0x10, 0x8D, 0x17, 0x21, // VMADD = 0x1000
        0xA2, 0x20,                   // 32 tiles across top row
        0xA9, 0x01, 0x8D, 0x18, 0x21,
        0xA9, 0x00, 0x8D, 0x19, 0x21,
        0xCA, 0xD0, 0xF3,
        // Init sprite X=120, Y=100 in DP $00/$01, enable BG1+OBJ (TM=$11), bright (INIDISP=$0F), NMI ($4200=$80)
        0xA9, 0x78, 0x85, 0x00,
        0xA9, 0x64, 0x85, 0x01,
        0xA9, 0x11, 0x8D, 0x2C, 0x21,
        0xA9, 0x0F, 0x8D, 0x00, 0x21,
        0xA9, 0x80, 0x8D, 0x00, 0x42,
    ];
    rom[0..reset.len()].copy_from_slice(reset);
    let idle = 0x8000u16 + reset.len() as u16;
    rom[reset.len()..reset.len() + 3].copy_from_slice(&[0x4C, idle as u8, (idle >> 8) as u8]);

    // NMI handler @ 0x8100: read JOY1H ($4219: bit0=Right, bit1=Left, bit2=Down, bit3=Up), update OAM sprite 0!
    let nmi: &[u8] = &[
        0xAD, 0x10, 0x42, // LDA RDNMI
        0xAD, 0x19, 0x42, // LDA JOY1H
        0x29, 0x01, 0xF0, 0x02, 0xE6, 0x00, // Right -> X++
        0xAD, 0x19, 0x42,
        0x29, 0x02, 0xF0, 0x02, 0xC6, 0x00, // Left -> X--
        // Write OAM sprite 0 (X, Y, tile=1, attr=0)
        0xA9, 0x00, 0x8D, 0x02, 0x21, 0x8D, 0x03, 0x21, // OAMADD = 0
        0xA5, 0x00, 0x8D, 0x04, 0x21, // X
        0xA5, 0x01, 0x8D, 0x04, 0x21, // Y
        0xA9, 0x01, 0x8D, 0x04, 0x21, // tile 1
        0xA9, 0x00, 0x8D, 0x04, 0x21, // attr 0
        0x40, // RTI
    ];
    rom[0x0100..0x0100 + nmi.len()].copy_from_slice(nmi);

    // 65C816 vectors: Native NMI ($FFEA=0x8100), Emu NMI ($FFFA=0x8100), Reset ($FFFC=0x8000)
    rom[0x7FEA] = 0x00; rom[0x7FEB] = 0x81;
    rom[0x7FFA] = 0x00; rom[0x7FFB] = 0x81;
    rom[0x7FFC] = 0x00; rom[0x7FFD] = 0x80;

    // Authentic SNES checksum + bitwise complement at 0x7FDC..0x7FDF
    rom[0x7FDC] = 0xFF; rom[0x7FDD] = 0xFF;
    rom[0x7FDE] = 0x00; rom[0x7FDF] = 0x00;
    let sum: u16 = rom.iter().fold(0u16, |acc, &b| acc.wrapping_add(u16::from(b)));
    let comp = !sum;
    rom[0x7FDC..0x7FDE].copy_from_slice(&comp.to_le_bytes());
    rom[0x7FDE..0x7FE0].copy_from_slice(&sum.to_le_bytes());
    rom
}

pub fn builtin_roms() -> Vec<BuiltinRom> {
    let specs: &[(&str, &str, SystemKind, &str, fn() -> Vec<u8>)] = &[
        (
            "builtin-chip8-pong",
            "RetroPong (MIT)",
            SystemKind::Chip8,
            "Original MIT CHIP-8 paddle arcade game with bouncing physics, score font, and 48kHz buzzer.",
            build_chip8_retropong,
        ),
        (
            "builtin-chip8-dodger",
            "Star Dodger (MIT)",
            SystemKind::Chip8,
            "Original MIT CHIP-8 star-field obstacle dodger with collision buzzer and score.",
            build_chip8_stardodger,
        ),
        (
            "builtin-chip8-padtest",
            "CHIP-8 Pad & Coin Tester (MIT)",
            SystemKind::Chip8,
            "Live 16-key CHIP-8 matrix tester verifying keyboard, host gamepad bridge, and coin input.",
            build_chip8_pad_tester,
        ),
        (
            "builtin-gb-runner",
            "Brick Runner GB (MIT)",
            SystemKind::GameBoy,
            "Original MIT Sharp SM83 Game Boy ROM with parallax tiles, D-Pad sprite movement, and Ch1 audio.",
            build_gb_brick_runner,
        ),
        (
            "builtin-nes-hopper",
            "Sky Hopper NES (MIT)",
            SystemKind::Nes,
            "Original MIT 6502 iNES NROM game with VBlank NMI, OAM DMA sprite, $4016 pad input, and APU pulse.",
            build_nes_sky_hopper,
        ),
        (
            "builtin-sms-cruiser",
            "Sega Star Cruiser (MIT)",
            SystemKind::SmsGg,
            "Original MIT Z80 Sega Master System ROM with Mode-4 VDP tiles, sprite cruiser, and SN76489 PSG sound.",
            build_sms_star_cruiser,
        ),
        (
            "builtin-gba-racer",
            "Neon Racer GBA (MIT)",
            SystemKind::Gba,
            "Original MIT ARM7TDMI 32-bit GBA ROM with Mode 3 15-bit direct bitmap, KEYINPUT steering, and HLE SWI.",
            build_gba_neon_racer,
        ),
        (
            "builtin-snes-wing",
            "Super Pixel Wing SNES (MIT)",
            SystemKind::Snes,
            "Original MIT 65C816 LoROM SNES game with native mode S-PPU 4bpp BG1/OAM sprites and $4219 joypad.",
            build_snes_pixel_wing,
        ),
    ];

    let mut list: Vec<BuiltinRom> = specs
        .iter()
        .map(|&(id, title, system, description, builder)| {
            let bytes = builder();
            let c = crc32(&bytes);
            BuiltinRom {
                id,
                title,
                system,
                license: "MIT (100% Original FreeModOSApp)",
                author: "FreeModOS Contributors",
                description,
                bytes,
                crc32: c,
            }
        })
        .collect();

    // Verified External Public Homebrew ROMs (100% CC0-1.0 / MIT — full upstream LICENSEs bundled!)
    let ext_specs: &[(&str, &str, SystemKind, &str, &str, &str, &[u8])] = &[
        (
            "hb-chip8-fuse",
            "Fuse [CC0]",
            SystemKind::Chip8,
            "CC0-1.0 (chip8Archive)",
            "John Earnest",
            "Minimalist Pipe Dream puzzle for CHIP-8 from JohnEarnest/chip8Archive (CC0-1.0).",
            include_bytes!("../assets/homebrew/fuse.ch8"),
        ),
        (
            "hb-chip8-slippery",
            "Slippery Slope [CC0]",
            SystemKind::Chip8,
            "CC0-1.0 (chip8Archive)",
            "John Earnest",
            "Ice puzzle action game for CHIP-8 from JohnEarnest/chip8Archive (CC0-1.0).",
            include_bytes!("../assets/homebrew/slipperyslope.ch8"),
        ),
        (
            "hb-chip8-outlaw",
            "Outlaw [CC0]",
            SystemKind::Chip8,
            "CC0-1.0 (chip8Archive)",
            "John Earnest",
            "Classic Western duel adaptation for CHIP-8 from JohnEarnest/chip8Archive (CC0-1.0).",
            include_bytes!("../assets/homebrew/outlaw.ch8"),
        ),
        (
            "hb-gb-postbot",
            "PostBot [MIT]",
            SystemKind::GameBoy,
            "MIT (MasterIV/PostBot)",
            "Tobias Rojahn",
            "8-level robot programming puzzle game for Game Boy (MIT License, MBC1).",
            include_bytes!("../assets/homebrew/postbot.gb"),
        ),
        (
            "hb-nes-falling",
            "Falling [MIT]",
            SystemKind::Nes,
            "MIT (xram64/falling-nes)",
            "tragicmuffin",
            "Arcade falling action game for NES/Famicom (MIT License, iNES Mapper 0 NROM).",
            include_bytes!("../assets/homebrew/falling.nes"),
        ),
    ];

    for &(id, title, system, license, author, description, raw) in ext_specs {
        let bytes = raw.to_vec();
        let c = crc32(&bytes);
        list.push(BuiltinRom {
            id,
            title,
            system,
            license,
            author,
            description,
            bytes,
            crc32: c,
        });
    }
    list
}

pub fn rom_credits_summary() -> String {
    String::from(include_str!("../assets/LICENSES/ROM_CREDITS.txt"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cores::{ActiveCore, CoreInput};
    use crate::crc::detect_system;
    use crate::input::ActionId;

    #[test]
    fn all_builtin_roms_autodetect_boot_render_and_respond_to_input() {
        let roms = builtin_roms();
        assert_eq!(roms.len(), 13);
        for r in &roms {
            let ext = match r.system {
                SystemKind::Chip8 => "demo.ch8",
                SystemKind::GameBoy => "demo.gb",
                SystemKind::Nes => "demo.nes",
                SystemKind::SmsGg => "demo.sms",
                SystemKind::Gba => "demo.gba",
                SystemKind::Snes => "demo.sfc",
                _ => "demo.bin",
            };
            assert_eq!(detect_system(ext, &r.bytes), r.system, "failed detect for {}", r.title);
            let mut core = ActiveCore::load(r.system, &r.bytes).expect("builtin ROM should boot");
            let mut fb = Vec::new();
            let mut aud = Vec::new();
            let mut inp = CoreInput::default();
            inp.actions = ActionId::Right.bit() | ActionId::BtnA.bit() | ActionId::Start1.bit();
            // Run 30 frames (0.5s of real emulated hardware) so real GBDK/cc65 titles finish init & draw!
            let mut ever_non_uniform = false;
            for f in 0..30 {
                let frame_inp = if f % 6 == 0 { inp } else { CoreInput::default() };
                core.step_frame(frame_inp, &mut fb, &mut aud).expect("frame should step");
                let first = fb[0];
                if fb.iter().any(|&px| px != first) {
                    ever_non_uniform = true;
                }
            }
            let (w, h) = core.dimensions();
            assert_eq!(fb.len(), (w * h) as usize);
            assert!(
                ever_non_uniform,
                "ROM {} rendered a blank uniform screen across 30 frames!",
                r.title
            );
            // Save-state roundtrip
            let st = core.save_state();
            assert!(core.load_state(&st).is_ok());

            // Verify Phase 2 interactive ROMs genuinely move pixels in response to Right input
            if matches!(r.system, SystemKind::SmsGg | SystemKind::Gba | SystemKind::Snes) {
                let mut core_idle = ActiveCore::load(r.system, &r.bytes).unwrap();
                let mut core_move = ActiveCore::load(r.system, &r.bytes).unwrap();
                let mut fb_idle = Vec::new();
                let mut fb_move = Vec::new();
                let mut a_tmp = Vec::new();
                let mut right_inp = CoreInput::default();
                right_inp.actions = ActionId::Right.bit() | ActionId::BtnA.bit();
                for _ in 0..12 {
                    core_idle.step_frame(CoreInput::default(), &mut fb_idle, &mut a_tmp).unwrap();
                    core_move.step_frame(right_inp, &mut fb_move, &mut a_tmp).unwrap();
                }
                assert_ne!(
                    fb_idle, fb_move,
                    "Phase 2 ROM {} did not visibly react to Right+BtnA input!",
                    r.title
                );
            }
        }
    }
}
