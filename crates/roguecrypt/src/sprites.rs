//! RogueCrypt — Custom procedural 16×16 pixel-art tiles, characters, monsters,
//! items, and pure-integer torchlight / fog-of-war pixel shader.

use gui_core::Color;

use crate::model::{EnemyKind, FxKind, ItemKind, Tile};

/// Pure-integer lighting modulation for a tile/sprite RGB pixel.
/// - `visible = true`: warm amber torchlight falloff (when `torch_glow = true`) or clean neutral light.
/// - `visible = false && explored = true`: cool blue fog-of-war dimming.
/// - `unexplored`: deep obsidian crypt void.
#[inline]
pub fn shade_pixel(col: Color, visible: bool, explored: bool, light: u8, torch_glow: bool) -> Color {
    if visible {
        let l = light as u32;
        if torch_glow {
            let r = ((col.r as u32) * (l + 32) / 255).min(255) as u8;
            let g = ((col.g as u32) * (l + 14) / 255).min(255) as u8;
            let b = ((col.b as u32) * l / 276).min(255) as u8;
            Color::rgb(r, g, b)
        } else {
            let scale = 148 + (l * 107) / 255;
            let r = ((col.r as u32) * scale / 255).min(255) as u8;
            let g = ((col.g as u32) * scale / 255).min(255) as u8;
            let b = ((col.b as u32) * scale / 255).min(255) as u8;
            Color::rgb(r, g, b)
        }
    } else if explored {
        // Cool midnight-blue fog-of-war
        let lum = ((col.r as u32) * 77 + (col.g as u32) * 150 + (col.b as u32) * 29) >> 8;
        let r = ((lum * 56) >> 8).min(255) as u8;
        let g = ((lum * 76) >> 8).min(255) as u8;
        let b = (((lum * 124) >> 8) + 18).min(255) as u8;
        Color::rgb(r, g, b)
    } else {
        Color::rgb(9, 12, 19)
    }
}

/// Pure-integer alpha blend of `fg` over `bg` with alpha `a` (`0..=255`).
#[inline]
pub fn blend_rgb(bg: Color, fg: Color, a: u8) -> Color {
    let sa = a as u32;
    let inv = 255 - sa;
    Color::rgb(
        ((fg.r as u32 * sa + bg.r as u32 * inv + 127) / 255) as u8,
        ((fg.g as u32 * sa + bg.g as u32 * inv + 127) / 255) as u8,
        ((fg.b as u32 * sa + bg.b as u32 * inv + 127) / 255) as u8,
    )
}

/// Sample base 16×16 procedural tile pixel `(px, py)` at map coords `(tx, ty)`.
pub fn sample_tile_pixel(tile: Tile, tx: i32, ty: i32, px: usize, py: usize) -> Color {
    let hash = ((tx as u32).wrapping_mul(73) ^ (ty as u32).wrapping_mul(151)) & 3;
    match tile {
        Tile::Void => Color::rgb(9, 12, 19),
        Tile::Wall => sample_wall(px, py, hash),
        Tile::Floor => sample_floor(px, py, hash),
        Tile::Corridor => sample_corridor(px, py, hash),
        Tile::DoorClosed => sample_door_closed(px, py),
        Tile::DoorOpen => sample_door_open(px, py, hash),
        Tile::Pillar => sample_pillar(px, py, hash),
        Tile::TrapArmed => sample_trap(px, py, false, hash),
        Tile::TrapSprung => sample_trap(px, py, true, hash),
        Tile::Fountain => sample_fountain(px, py, true),
        Tile::FountainDry => sample_fountain(px, py, false),
        Tile::StairsDown => sample_stairs(px, py),
    }
}

fn sample_wall(px: usize, py: usize, hash: u32) -> Color {
    // Beveled stone dungeon masonry with mortar lines and highlight cap
    if py == 0 {
        return Color::rgb(108, 120, 144);
    }
    if py == 15 {
        return Color::rgb(30, 36, 50);
    }
    let row_mortar = py == 5 || py == 10;
    let brick_row = if py < 5 { 0 } else if py < 10 { 1 } else { 2 };
    let v_mortar = match brick_row {
        0 => px == 7 || px == 15,
        1 => px == 3 || px == 11,
        _ => px == 6 || px == 14,
    };
    if row_mortar || v_mortar {
        return Color::rgb(32, 38, 52);
    }
    let top_bevel = py == 1 || py == 6 || py == 11;
    let left_bevel = match brick_row {
        0 => px == 0 || px == 8,
        1 => px == 4 || px == 12,
        _ => px == 7 || px == 15,
    };
    if top_bevel {
        Color::rgb(92, 104, 126)
    } else if left_bevel {
        Color::rgb(78, 89, 110)
    } else if ((px + py + hash as usize) & 7) == 0 {
        Color::rgb(54, 62, 80)
    } else {
        Color::rgb(66, 75, 94)
    }
}

fn sample_floor(px: usize, py: usize, hash: u32) -> Color {
    // Warm dark-slate flagstones with crisp joints
    if px == 0 || py == 0 {
        return Color::rgb(34, 38, 48);
    }
    if (px == 8 && py < 8) || (py == 8 && px >= 8) {
        return Color::rgb(38, 42, 54);
    }
    let base = if (hash & 1) == 0 {
        Color::rgb(54, 58, 70)
    } else {
        Color::rgb(50, 54, 66)
    };
    if px == 1 || py == 1 {
        Color::rgb(62, 67, 80)
    } else if ((px * 3 + py * 5 + hash as usize) % 19) == 0 {
        Color::rgb(44, 48, 60)
    } else {
        base
    }
}

fn sample_corridor(px: usize, py: usize, hash: u32) -> Color {
    if px == 0 || py == 0 || py == 8 || (px == 8 && (py / 4) % 2 == 0) {
        return Color::rgb(29, 33, 44);
    }
    if ((px + py + hash as usize) % 7) == 0 {
        Color::rgb(42, 46, 58)
    } else {
        Color::rgb(48, 52, 65)
    }
}

fn sample_door_closed(px: usize, py: usize) -> Color {
    if px == 0 || px == 15 || py == 0 || py == 15 {
        return Color::rgb(48, 54, 68);
    }
    // Wrought-iron horizontal bands
    if py == 4 || py == 11 {
        return Color::rgb(66, 74, 88);
    }
    // Brass ring handle
    if (px == 11 || px == 12) && (py == 7 || py == 8) {
        return Color::rgb(236, 188, 64);
    }
    // Oak planks
    if px % 4 == 0 {
        Color::rgb(82, 50, 26)
    } else {
        Color::rgb(138, 86, 44)
    }
}

fn sample_door_open(px: usize, py: usize, hash: u32) -> Color {
    if px <= 2 || px >= 13 {
        if py <= 2 || py >= 13 {
            return Color::rgb(78, 84, 98);
        }
        return Color::rgb(122, 74, 38);
    }
    sample_floor(px, py, hash)
}

fn sample_pillar(px: usize, py: usize, hash: u32) -> Color {
    if px < 3 || px > 12 || py < 2 || py > 13 {
        return sample_floor(px, py, hash);
    }
    if py == 2 || py == 13 || px == 3 || px == 12 {
        return Color::rgb(44, 50, 66);
    }
    if py == 3 || py == 4 {
        return Color::rgb(142, 154, 178);
    }
    // Fluted cylindrical shading
    match px {
        4 | 5 => Color::rgb(130, 142, 166),
        6 | 7 | 8 => Color::rgb(106, 118, 142),
        9 | 10 => Color::rgb(82, 92, 114),
        _ => Color::rgb(64, 72, 92),
    }
}

fn sample_trap(px: usize, py: usize, sprung: bool, hash: u32) -> Color {
    let bg = sample_floor(px, py, hash);
    if !sprung {
        // Subtle recessed stone trigger plate
        if (px == 4 || px == 11) && (py >= 4 && py <= 11)
            || (py == 4 || py == 11) && (px >= 4 && px <= 11)
        {
            return Color::rgb(74, 62, 58);
        }
        return bg;
    }
    // Gleaming iron spikes in a 2x2 cluster
    let spike = ((px == 5 || px == 10) && (py >= 4 && py <= 7))
        || ((px == 6 || px == 11) && (py >= 9 && py <= 12));
    if spike {
        if py == 4 || py == 9 {
            Color::rgb(245, 248, 255)
        } else {
            Color::rgb(176, 78, 78)
        }
    } else if (px >= 4 && px <= 12) && (py >= 4 && py <= 12) {
        Color::rgb(40, 36, 44)
    } else {
        bg
    }
}

fn sample_fountain(px: usize, py: usize, active: bool) -> Color {
    let dx = px as i32 - 8;
    let dy = py as i32 - 8;
    let d2 = dx * dx + dy * dy;
    if d2 > 46 {
        return sample_floor(px, py, 0);
    }
    if d2 >= 30 {
        return Color::rgb(112, 124, 146); // Carved stone rim
    }
    if active {
        if d2 <= 5 {
            Color::rgb(190, 250, 255) // Shimmering center spout
        } else if ((px + py) & 3) == 0 {
            Color::rgb(74, 218, 242)
        } else {
            Color::rgb(34, 152, 210)
        }
    } else {
        Color::rgb(46, 54, 66)
    }
}

fn sample_stairs(px: usize, py: usize) -> Color {
    if px == 0 || px == 15 || py == 0 || py == 15 {
        return Color::rgb(96, 82, 134);
    }
    // Descending spiral steps into glowing amethyst-emerald portal
    let step = (py / 3) as usize;
    if px >= step * 2 && px <= 14 {
        if py % 3 == 0 {
            Color::rgb(192, 148, 255) // Step highlight
        } else {
            match step {
                0 => Color::rgb(124, 96, 178),
                1 => Color::rgb(102, 76, 156),
                2 => Color::rgb(78, 56, 136),
                3 => Color::rgb(52, 188, 168),
                _ => Color::rgb(46, 232, 198),
            }
        }
    } else {
        Color::rgb(26, 20, 44)
    }
}

// ============================================================================
// 16×16 Foreground Pixel-Art Sprites (Transparent '.' overlays)
// ============================================================================

pub const SPRITE_HERO: [&str; 16] = [
    "......YYYY......",
    ".....YYWWYY.....",
    ".....SSSSSS.....",
    "....SSKKSSKS....",
    "....SSSSSSSS....",
    ".....BBBBBB.....",
    "..C.BBBBBBBB.W..",
    "..CCBBYYYYBBWW..",
    "..CCBBYYYYBBW...",
    "..CCBBBBBBBBW...",
    "...CBBSSSSBB....",
    "....BBBBBBBB....",
    ".....DD..DD.....",
    ".....DD..DD.....",
    "....KKK..KKK....",
    "................",
];

pub const SPRITE_GOBLIN: [&str; 16] = [
    "................",
    "....GG....GG....",
    "...GGGGGGGGGG...",
    "....GYYGGYYG....",
    "....GGGGGGGG....",
    ".....GGKKGG.....",
    "....RRRRRRRR....",
    "...GRRRRRRRRG...",
    "...GRRYYYYRRG...",
    "....RRRRRRRR.S..",
    ".....RRRRRR.SS..",
    ".....GG..GG.S...",
    ".....GG..GG.....",
    "....KKK..KKK....",
    "................",
    "................",
];

pub const SPRITE_SKELETON: [&str; 16] = [
    ".....WWWWWW.....",
    "....WWWWWWWW....",
    "....WWKWWKWW....",
    "....WWWWWWWW....",
    ".....WWKKWW.....",
    "......WWWW......",
    "...SS.WWWW.WW...",
    "..SSSWKWWKWW.S..",
    "..SSSWWWWWWW.S..",
    "..SSSWKWWKWW.S..",
    "...SS.WWWW......",
    ".....WW..WW.....",
    ".....WW..WW.....",
    "....WWW..WWW....",
    "................",
    "................",
];

pub const SPRITE_SLIME: [&str; 16] = [
    "................",
    "................",
    "................",
    "......GGGG......",
    "....GGLLLLGG....",
    "...GLLWWWWLLG...",
    "..GLLWLLLLLLLG..",
    "..GLLLLLLLLLLG..",
    ".GLLKKLLLLKKLLG.",
    ".GLLLLLLLLLLLLG.",
    ".GLLLLDDDDLLLLG.",
    ".GGLLDDDDDDLLGG.",
    "..GGGGGGGGGGGG..",
    "...DDDDDDDDDD...",
    "................",
    "................",
];

pub const SPRITE_WRAITH: [&str; 16] = [
    ".....PPPPPP.....",
    "....PPPPPPPP....",
    "...PPPDDDDPPP...",
    "...PPDMDDMDPP...",
    "...PPPDDDDPPP...",
    "..PPPPPPPPPPPP..",
    "..PPVVPPPPVVPP..",
    ".PPPPVVPPVVPPPP.",
    ".PPPPPPPPPPPPPP.",
    "..PPPPPPPPPPPP..",
    "..PPP.PPPP.PPP..",
    "...PP..PP..PP...",
    "...P...PP...P...",
    ".......P........",
    "................",
    "................",
];

pub const SPRITE_BOSS: [&str; 16] = [
    "..Y...YYYY...Y..",
    "..YY.YYYYYY.YY..",
    "...YKKKKKKKKY...",
    "...KKRRKKRRKK...",
    "...KKKKKKKKKK...",
    "..RRRRYYYYRRRR..",
    ".RRRRRKKKKRRRRR.",
    ".RRRKKYYYYKKRRR.",
    ".RRRKKKKKKKKRRR.",
    ".RRRRRKKKKRRRRR.",
    "..RRRKKKKKKRRR..",
    "..RR.KKYYKK.RR..",
    ".....KK..KK.....",
    "....YYY..YYY....",
    "................",
    "................",
];

pub const SPRITE_CHEST_CLOSED: [&str; 16] = [
    "................",
    "................",
    "................",
    "...YYYYYYYYYY...",
    "..YBBBBBBBBBBY..",
    "..YBBBBBBBBBBY..",
    "..YYYYYYYYYYYY..",
    "..YBBBBYYBBBBY..",
    "..YBBBBYYBBBBY..",
    "..YBBBBBBBBBBY..",
    "..YBBBBBBBBBBY..",
    "..YYYYYYYYYYYY..",
    "...KKKKKKKKKK...",
    "................",
    "................",
    "................",
];

pub const SPRITE_CHEST_OPEN: [&str; 16] = [
    "................",
    "...YYYYYYYYYY...",
    "..YKKKKKKKKKKY..",
    "..YYYYYYYYYYYY..",
    "..YDDDDDDDDDDY..",
    "..YDDDDDDDDDDY..",
    "..YBBBBBBBBBBY..",
    "..YBBBBYYBBBBY..",
    "..YBBBBBBBBBBY..",
    "..YBBBBBBBBBBY..",
    "..YYYYYYYYYYYY..",
    "...KKKKKKKKKK...",
    "................",
    "................",
    "................",
    "................",
];

pub const SPRITE_POTION: [&str; 16] = [
    "................",
    "................",
    "......BBBB......",
    "......BBBB......",
    ".....SSSSSS.....",
    "......SSSS......",
    ".....SRRRRS.....",
    "....SRWWRRRS....",
    "...SRWWRRRRRS...",
    "...SRRRRRRRRS...",
    "...SRRRRRRRRS...",
    "....SRRRRRRS....",
    ".....SSSSSS.....",
    "................",
    "................",
    "................",
];

pub const SPRITE_SCROLL: [&str; 16] = [
    "................",
    "................",
    "....YYYYYYYY....",
    "...YWWWWWWWWY...",
    "...YWWCCCCWWY...",
    "...YWWWWWWWWY...",
    "...YWWCCCCWWY...",
    "...YWWCWWCWWY...",
    "...YWWCCCCWWY...",
    "...YWWWWWWWWY...",
    "...YWWWWWWWWY...",
    "....YYYYYYYY....",
    "................",
    "................",
    "................",
    "................",
];

pub const SPRITE_GOLD: [&str; 16] = [
    "................",
    "................",
    "................",
    "................",
    "......YYYY......",
    ".....YYWWYY.....",
    "....YYYYYYYY....",
    "...YYYYYYYYYY...",
    "..YYWWYYYYWWYY..",
    "..YYYYYYYYYYYY..",
    "...YYYYYYYYYY...",
    "....DDDDDDDD....",
    "................",
    "................",
    "................",
    "................",
];

pub const SPRITE_SWORD: [&str; 16] = [
    "................",
    "............SS..",
    "...........SWS..",
    "..........SWS...",
    ".........SWS....",
    "........SWS.....",
    ".......SWS......",
    "......SWS.......",
    "....YSWS........",
    ".....YY.........",
    "....BYY.........",
    "...BB..Y........",
    "..YY............",
    "................",
    "................",
    "................",
];

pub const SPRITE_ARMOR: [&str; 16] = [
    "................",
    "................",
    "....SS....SS....",
    "...SSSS..SSSS...",
    "..SSSSSSSSSSSS..",
    "..SSSWWWWWSSSS..",
    "...SSSWWWWSSS...",
    "...SSSYWWYSSS...",
    "...SSSSSSSSSS...",
    "...SSSDDDDSSS...",
    "....SSSSSSSS....",
    "....SS....SS....",
    "................",
    "................",
    "................",
    "................",
];

pub fn enemy_sprite(kind: EnemyKind) -> &'static [&'static str; 16] {
    match kind {
        EnemyKind::Goblin => &SPRITE_GOBLIN,
        EnemyKind::Slime => &SPRITE_SLIME,
        EnemyKind::Skeleton => &SPRITE_SKELETON,
        EnemyKind::Wraith => &SPRITE_WRAITH,
        EnemyKind::CryptLord => &SPRITE_BOSS,
    }
}

pub fn item_sprite(kind: ItemKind) -> &'static [&'static str; 16] {
    match kind {
        ItemKind::HealthPotion => &SPRITE_POTION,
        ItemKind::ManaScroll => &SPRITE_SCROLL,
        ItemKind::Gold => &SPRITE_GOLD,
        ItemKind::Weapon => &SPRITE_SWORD,
        ItemKind::Armor => &SPRITE_ARMOR,
    }
}

pub fn palette_char(ch: u8) -> Option<Color> {
    match ch {
        b'.' => None,
        b'W' => Some(Color::rgb(245, 248, 255)),
        b'S' => Some(Color::rgb(186, 200, 220)),
        b'Y' => Some(Color::rgb(248, 204, 72)),
        b'B' => Some(Color::rgb(78, 128, 228)),
        b'C' => Some(Color::rgb(66, 224, 242)),
        b'D' => Some(Color::rgb(52, 60, 78)),
        b'K' => Some(Color::rgb(22, 24, 34)),
        b'G' => Some(Color::rgb(76, 214, 108)),
        b'L' => Some(Color::rgb(138, 246, 152)),
        b'R' => Some(Color::rgb(232, 68, 76)),
        b'P' => Some(Color::rgb(138, 92, 232)),
        b'V' => Some(Color::rgb(188, 134, 255)),
        b'M' => Some(Color::rgb(252, 92, 226)),
        _ => None,
    }
}

/// Special palette override for chest wood brown vs knight royal blue.
pub fn palette_char_chest(ch: u8) -> Option<Color> {
    if ch == b'B' {
        return Some(Color::rgb(148, 92, 42));
    }
    palette_char(ch)
}

pub fn sample_sprite_pixel(
    sprite: &[&str; 16],
    px: usize,
    py: usize,
    is_chest: bool,
) -> Option<Color> {
    let ch = sprite[py].as_bytes()[px];
    if is_chest {
        palette_char_chest(ch)
    } else {
        palette_char(ch)
    }
}

/// Overlay pixel FX tint on top of a tile pixel.
pub fn apply_fx_pixel(base: Color, fx: FxKind, px: usize, py: usize) -> Color {
    let dx = px as i32 - 8;
    let dy = py as i32 - 8;
    let d2 = dx * dx + dy * dy;
    match fx {
        FxKind::Fire => {
            if d2 <= 18 {
                blend_rgb(base, Color::rgb(255, 226, 92), 190)
            } else if d2 <= 42 {
                blend_rgb(base, Color::rgb(248, 104, 32), 160)
            } else {
                base
            }
        }
        FxKind::Slash => {
            if (px as i32 - py as i32).abs() <= 1 && px >= 2 && px <= 13 {
                blend_rgb(base, Color::rgb(255, 108, 108), 210)
            } else {
                base
            }
        }
        FxKind::Shield => {
            if (28..=49).contains(&d2) {
                blend_rgb(base, Color::rgb(82, 224, 255), 185)
            } else {
                base
            }
        }
        FxKind::Blink => {
            if (16..=44).contains(&d2) {
                blend_rgb(base, Color::rgb(176, 128, 255), 170)
            } else {
                base
            }
        }
        FxKind::Heal => {
            if (px == 7 || px == 8) && (4..=11).contains(&py)
                || (py == 7 || py == 8) && (4..=11).contains(&px)
            {
                blend_rgb(base, Color::rgb(78, 242, 162), 200)
            } else {
                base
            }
        }
    }
}
