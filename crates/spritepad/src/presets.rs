//! Curated pixel-art palettes and multi-frame animated starter presets.

use alloc::vec;
use alloc::vec::Vec;

/// Opaque color helper (`0xFFRRGGBB`).
pub const fn opaque(rgb: u32) -> u32 {
    0xFF00_0000 | (rgb & 0x00FF_FFFF)
}

pub const TRANSPARENT: u32 = 0x0000_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteKind {
    Studio,
    Pico,
    Pastel,
}

impl PaletteKind {
    pub const ALL: [Self; 3] = [Self::Studio, Self::Pico, Self::Pastel];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Studio => "Studio",
            Self::Pico => "PICO",
            Self::Pastel => "Pastel",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            Self::Studio => 0,
            Self::Pico => 1,
            Self::Pastel => 2,
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Pico,
            2 => Self::Pastel,
            _ => Self::Studio,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let s = name.trim();
        if s.eq_ignore_ascii_case("studio") || s == "0" {
            Some(Self::Studio)
        } else if s.eq_ignore_ascii_case("pico") || s.eq_ignore_ascii_case("pico8") || s == "1" {
            Some(Self::Pico)
        } else if s.eq_ignore_ascii_case("pastel") || s == "2" {
            Some(Self::Pastel)
        } else {
            None
        }
    }

    /// 24 carefully balanced pixel-art swatches (6 cols x 4 rows).
    pub const fn colors(self) -> [u32; 24] {
        match self {
            Self::Studio => [
                // Row 1: neutrals & metals
                opaque(0x141824), opaque(0x2D3548), opaque(0x525F7A), opaque(0x8898B5), opaque(0xC6D2E3), opaque(0xF8FAFC),
                // Row 2: warm reds, pinks, golds
                opaque(0x7F1D3A), opaque(0xD92654), opaque(0xF472B6), opaque(0xF97316), opaque(0xFBBF24), opaque(0xFEF08A),
                // Row 3: greens & teals
                opaque(0x14532D), opaque(0x16A34A), opaque(0x4ADE80), opaque(0x0D9488), opaque(0x22D3EE), opaque(0xA5F3FC),
                // Row 4: blues, purples, skin/wood
                opaque(0x1E3A8A), opaque(0x2563EB), opaque(0x60A5FA), opaque(0x7C3AED), opaque(0xC084FC), opaque(0xD97757),
            ],
            Self::Pico => [
                // Classic PICO-8 16 + 8 extended tones
                opaque(0x000000), opaque(0x1D2B53), opaque(0x7E2553), opaque(0x008751), opaque(0xAB5236), opaque(0x5F574F),
                opaque(0xC2C3C7), opaque(0xFFF1E8), opaque(0xFF004D), opaque(0xFFA300), opaque(0xFFEC27), opaque(0x00E436),
                opaque(0x29ADFF), opaque(0x83769C), opaque(0xFF77A8), opaque(0xFFCCAA), opaque(0x291814), opaque(0x111D35),
                opaque(0x422136), opaque(0x125359), opaque(0x742F29), opaque(0x49333B), opaque(0xA28879), opaque(0xF3EF7D),
            ],
            Self::Pastel => [
                // Cozy pastel & retro indie palette
                opaque(0x231F32), opaque(0x433B5C), opaque(0x746A94), opaque(0xB4ABC9), opaque(0xE8E2F2), opaque(0xFFFBF5),
                opaque(0xC94C6A), opaque(0xF2849E), opaque(0xFFB5C5), opaque(0xF6A87A), opaque(0xFFD68A), opaque(0xFFF2B2),
                opaque(0x3B7A69), opaque(0x68B89A), opaque(0xA8E6CF), opaque(0x4E9CB8), opaque(0x8BD3E6), opaque(0xC8F0FA),
                opaque(0x4A5899), opaque(0x7B8CDE), opaque(0xB8C0FF), opaque(0x9D6BC7), opaque(0xD5AAFF), opaque(0xD4A373),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    Knight,
    Slime,
    Ship,
}

impl PresetKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Knight => "Knight",
            Self::Slime => "Slime",
            Self::Ship => "Ship",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Knight => "Knight Walk",
            Self::Slime => "Emerald Slime",
            Self::Ship => "Starfighter",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let s = name.trim();
        if s.eq_ignore_ascii_case("knight") || s == "0" {
            Some(Self::Knight)
        } else if s.eq_ignore_ascii_case("slime") || s == "1" {
            Some(Self::Slime)
        } else if s.eq_ignore_ascii_case("ship") || s.eq_ignore_ascii_case("starfighter") || s == "2" {
            Some(Self::Ship)
        } else {
            None
        }
    }
}

fn parse_art(width: usize, height: usize, rows: &[&str], map: fn(u8) -> u32) -> Vec<u32> {
    let mut out = vec![TRANSPARENT; width * height];
    for (y, row) in rows.iter().take(height).enumerate() {
        for (x, &b) in row.as_bytes().iter().take(width).enumerate() {
            out[y * width + x] = map(b);
        }
    }
    out
}

fn knight_color(ch: u8) -> u32 {
    match ch {
        b'k' => opaque(0x141824), // deep ink outline
        b'p' => opaque(0xF472B6), // bright rose plume
        b'r' => opaque(0xD92654), // crimson plume shadow
        b'w' => opaque(0xF8FAFC), // bright steel highlight
        b's' => opaque(0xC6D2E3), // light steel
        b'm' => opaque(0x8898B5), // mid steel
        b'd' => opaque(0x525F7A), // dark steel
        b'c' => opaque(0x22D3EE), // glowing cyan visor
        b'b' => opaque(0x2563EB), // royal cobalt armor
        b'n' => opaque(0x1E3A8A), // navy shadow
        b'g' => opaque(0xFBBF24), // gold trim
        b'y' => opaque(0xFEF08A), // gold gleam
        b'o' => opaque(0xD97757), // leather/hilt
        _ => TRANSPARENT,
    }
}

fn slime_color(ch: u8) -> u32 {
    match ch {
        b'k' => opaque(0x14532D), // dark green outline
        b'g' => opaque(0x16A34A), // mid emerald
        b'l' => opaque(0x4ADE80), // bright lime body
        b't' => opaque(0x22D3EE), // cyan inner glow
        b'w' => opaque(0xF8FAFC), // white gloss
        b'e' => opaque(0x141824), // cute dark eye
        b'p' => opaque(0xF472B6), // rosy cheek
        b's' => opaque(0x2D3548), // soft shadow
        _ => TRANSPARENT,
    }
}

fn ship_color(ch: u8) -> u32 {
    match ch {
        b'k' => opaque(0x141824), // outline
        b'w' => opaque(0xF8FAFC), // hull white
        b's' => opaque(0xC6D2E3), // hull silver
        b'm' => opaque(0x8898B5), // hull mid
        b'd' => opaque(0x525F7A), // hull dark
        b'c' => opaque(0x22D3EE), // cockpit cyan
        b'a' => opaque(0xA5F3FC), // cockpit glare
        b'b' => opaque(0x2563EB), // cockpit deep
        b'r' => opaque(0xD92654), // crimson stripe
        b'p' => opaque(0xF472B6), // magenta stripe
        b'o' => opaque(0xF97316), // thruster orange
        b'y' => opaque(0xFBBF24), // thruster gold
        b'f' => opaque(0xFEF08A), // thruster core
        _ => TRANSPARENT,
    }
}

/// Returns `(width, height, frames, default_fps, palette, fg_color, bg_color)`.
pub fn build_preset(kind: PresetKind) -> (usize, usize, Vec<Vec<u32>>, u8, PaletteKind, u32, u32) {
    match kind {
        PresetKind::Knight => {
            // 16x16 4-frame hero knight walk cycle
            let f0 = [
                ".....rpp........",
                "....rpppr.......",
                ".....ksk........",
                "....kwwsk.......",
                "...kwssmsk..w...",
                "...kskckdk..w...",
                "....kmdmk..kwk..",
                "...kgbbbgk.ksk..",
                "..ksgbbbgk.ksk..",
                "..kskbbbgkkok...",
                "..ksknynbk.k....",
                "...kkbbnnk......",
                "....kdk.kdk.....",
                "...ksk...kdk....",
                "...kkk...kkk....",
                "................",
            ];
            let f1 = [
                "................",
                "....rpp.........",
                "...rpppr........",
                "....kwwsk.......",
                "...kwssmsk......",
                "...kskckdk..w...",
                "....kmdmk...w...",
                "...kgbbbgk.kwk..",
                "..ksgbbbgk.ksk..",
                "..kskbbbgkkok...",
                "..ksknynbk.k....",
                "...kkbbnnk......",
                "....kdkkdk......",
                "....kskksk......",
                "....kkkkkk......",
                "................",
            ];
            let f2 = [
                ".....rpp........",
                "....rpppr.......",
                ".....ksk........",
                "....kwwsk...w...",
                "...kwssmsk..w...",
                "...kskckdk.kwk..",
                "....kmdmk..ksk..",
                "...kgbbbgk.ksk..",
                "..ksgbbbgkkok...",
                "..kskbbbgk.k....",
                "..ksknynbk......",
                "...kkbbnnk......",
                "...kdk..kdk.....",
                "..kdk....ksk....",
                "..kkk....kkk....",
                "................",
            ];
            let f3 = [
                "................",
                ".....rpp........",
                "....rpppr.......",
                "....kwwsk.......",
                "...kwssmsk......",
                "...kskckdk..w...",
                "....kmdmk...w...",
                "...kgbbbgk.kwk..",
                "..ksgbbbgk.ksk..",
                "..kskbbbgkkok...",
                "..ksknynbk.k....",
                "...kkbbnnk......",
                "....kdkkdk......",
                "....kskkdk......",
                "....kkkkkk......",
                "................",
            ];
            let frames = vec![
                parse_art(16, 16, &f0, knight_color),
                parse_art(16, 16, &f1, knight_color),
                parse_art(16, 16, &f2, knight_color),
                parse_art(16, 16, &f3, knight_color),
            ];
            (16, 16, frames, 6, PaletteKind::Studio, opaque(0xF472B6), opaque(0x22D3EE))
        }
        PresetKind::Slime => {
            // 16x16 4-frame bouncy slime
            let f0 = [
                "................",
                "................",
                "................",
                ".....kkkkkk.....",
                "...kkllllllkk...",
                "..kllwwllllllk..",
                ".kllwllltlllllk.",
                ".kllllttttllllk.",
                ".klllelllllellk.",
                ".kllpeltttleplk.",
                ".kggggggggggggk.",
                "..kggggggggggk..",
                "...kkkkkkkkkk...",
                "...ssssssssss...",
                "................",
                "................",
            ];
            let f1 = [
                "................",
                "................",
                "................",
                "................",
                "................",
                "....kkkkkkkk....",
                "..kkllllllllkk..",
                ".kllwwlllllllk..",
                "kllwllttttllllk.",
                "klllellllllellk.",
                "kllpelttttelplk.",
                "kgggggggggggggk.",
                ".kkkkkkkkkkkkk..",
                "..ssssssssssss..",
                "................",
                "................",
            ];
            let f2 = [
                "................",
                ".....kkkkkk.....",
                "....kllllllk....",
                "...kllwwllllk...",
                "...kllwlllllk...",
                "..kllllttllllk..",
                "..klllelllellk..",
                "..kllpeltepllk..",
                "..kllllllllllk..",
                "...kggggggggk...",
                "....kkkkkkkk....",
                "................",
                "................",
                ".....ssssss.....",
                "................",
                "................",
            ];
            let f3 = [
                "................",
                "................",
                ".....kkkkkk.....",
                "....kllllllk....",
                "...kllwwllllk...",
                "..kllwllttlllk..",
                "..kllllttttllk..",
                "..klllelllellk..",
                "..kllpeltepllk..",
                "..kggggggggggk..",
                "...kggggggggk...",
                "....kkkkkkkk....",
                "................",
                "....ssssssss....",
                "................",
                "................",
            ];
            let frames = vec![
                parse_art(16, 16, &f0, slime_color),
                parse_art(16, 16, &f1, slime_color),
                parse_art(16, 16, &f2, slime_color),
                parse_art(16, 16, &f3, slime_color),
            ];
            (16, 16, frames, 7, PaletteKind::Studio, opaque(0x4ADE80), opaque(0x16A34A))
        }
        PresetKind::Ship => {
            // 24x24 4-frame arcade starfighter with animated plasma exhaust
            let base = [
                "...........kk...........",
                "..........kwwk..........",
                "..........kwwk..........",
                ".........kwsswk.........",
                ".........kwsswk.........",
                "........kwkcckwk........",
                "........kwkackwk........",
                ".......kwskcckswk.......",
                ".......kwskbbkswk.......",
                "......kwwskbbkswwk......",
                "....kkpwwsmmmmmswwpkk...",
                "...krrpwwsmmmmmswwprrk..",
                "..krrppwwsdddddswwpprrk.",
                ".krrpppwwsdddddswwppprrk",
                ".kddppppwsdddddswwpppddk",
                ".kddk..kwwsmmmswwk..kddk",
                ".kkk....kwwssswwk....kkk",
                "........kdddddddk.......",
                ".........kdk.kdk........",
            ];
            let flames: [&[&str]; 4] = [
                &[
                    ".........oyy.yyo........",
                    ".........ofy.yfo........",
                    "..........oo.oo.........",
                    "..........o...o.........",
                    "........................",
                ],
                &[
                    ".........oyy.yyo........",
                    ".........off.ffo........",
                    ".........oyy.yyo........",
                    "..........oo.oo.........",
                    "..........o...o.........",
                ],
                &[
                    ".........oyy.yyo........",
                    "..........oo.oo.........",
                    "..........y...y.........",
                    "........................",
                    "........................",
                ],
                &[
                    ".........oyy.yyo........",
                    ".........ofy.yfo........",
                    ".........oyy.yyo........",
                    "..........o...o.........",
                    "........................",
                ],
            ];
            let mut frames = Vec::with_capacity(4);
            for tail in flames {
                let mut all_rows: Vec<&str> = Vec::with_capacity(24);
                all_rows.extend_from_slice(&base);
                all_rows.extend_from_slice(tail);
                frames.push(parse_art(24, 24, &all_rows, ship_color));
            }
            (24, 24, frames, 10, PaletteKind::Studio, opaque(0x22D3EE), opaque(0xF97316))
        }
    }
}
