//! TileForge — Procedural 16×16 RGBA pixel art generator for all 24 built-in tiles,
//! Tileset PNG export/import (`96×64`, 6×4 grid), and flattened map PNG rendering.
//! 100% pure integer (`#![deny(clippy::float_arithmetic)]`), heap-backed for 64 KiB stack safety.

use alloc::{vec, vec::Vec};
use studio_io::{encode_png, RgbaImage};

use crate::model::{
    MapData, MASK_E, MASK_N, MASK_S, MASK_W, TILE_BRIDGE, TILE_BUSH, TILE_CHEST, TILE_CLIFF,
    TILE_COBBLE, TILE_COUNT, TILE_CRATE, TILE_CRYSTAL, TILE_DIRT, TILE_DOOR, TILE_EMPTY,
    TILE_FENCE, TILE_FLOWERS, TILE_GRASS, TILE_LAVA, TILE_PINE, TILE_ROOF_BLUE, TILE_ROOF_RED,
    TILE_SIZE, TILE_SPIKES, TILE_STAIRS, TILE_TORCH, TILE_WALL_CORNER, TILE_WALL_FRONT,
    TILE_WALL_TOP, TILE_WATER, TILE_WOOD_FLOOR, TILESET_PNG_COLS, TILESET_PNG_ROWS,
};

pub const TRANSPARENT: u32 = 0x0000_0000;

#[inline]
pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    RgbaImage::pack(r, g, b, a)
}

#[inline]
pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    RgbaImage::pack(r, g, b, 255)
}

/// Straight-alpha composite `src` over opaque/translucent `dst` (pure integer).
#[inline]
pub fn blend_argb(dst: u32, src: u32) -> u32 {
    let (sr, sg, sb, sa) = RgbaImage::unpack(src);
    if sa == 0 {
        return dst;
    }
    if sa == 255 {
        return src;
    }
    let (dr, dg, db, da) = RgbaImage::unpack(dst);
    if da == 0 {
        return src;
    }
    let a = sa as u32;
    let inv = 255 - a;
    let nr = ((sr as u32 * a + dr as u32 * inv + 127) / 255) as u8;
    let ng = ((sg as u32 * a + dg as u32 * inv + 127) / 255) as u8;
    let nb = ((sb as u32 * a + db as u32 * inv + 127) / 255) as u8;
    let na = (a + ((da as u32 * inv + 127) / 255)).min(255) as u8;
    rgba(nr, ng, nb, na)
}

/// Deterministic integer hash for crisp organic pixel art textures.
#[inline]
const fn hash2(x: u32, y: u32, seed: u32) -> u32 {
    let mut h = x.wrapping_mul(374_761_393)
        ^ y.wrapping_mul(668_265_263)
        ^ seed.wrapping_mul(1_442_695_041);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tileset {
    /// 24 tiles, each 16×16 = 256 pixels in `0xAARRGGBB`.
    pub tiles: Vec<[u32; 256]>,
}

impl Tileset {
    pub fn build_default() -> Self {
        let mut tiles = Vec::with_capacity(TILE_COUNT);
        for id in 1..=(TILE_COUNT as u8) {
            tiles.push(generate_tile(id));
        }
        Self { tiles }
    }

    #[inline]
    pub fn get_tile(&self, tile_id: u8) -> Option<&[u32; 256]> {
        if tile_id >= 1 && (tile_id as usize) <= self.tiles.len() {
            Some(&self.tiles[(tile_id - 1) as usize])
        } else {
            None
        }
    }

    #[inline]
    pub fn pixel(&self, tile_id: u8, px: u32, py: u32) -> u32 {
        if px < TILE_SIZE && py < TILE_SIZE {
            if let Some(t) = self.get_tile(tile_id) {
                return t[(py as usize) * (TILE_SIZE as usize) + (px as usize)];
            }
        }
        TRANSPARENT
    }

    /// Render the 24-tile tileset into a `96×64` (6 cols × 4 rows) RGBA `RgbaImage`.
    pub fn to_png_image(&self) -> RgbaImage {
        let w = TILESET_PNG_COLS * TILE_SIZE;
        let h = TILESET_PNG_ROWS * TILE_SIZE;
        let mut img = RgbaImage::new(w, h, TRANSPARENT).unwrap_or(RgbaImage {
            width: w,
            height: h,
            pixels: vec![TRANSPARENT; (w * h) as usize],
        });
        for i in 0..TILE_COUNT.min(self.tiles.len()) {
            let col = (i as u32) % TILESET_PNG_COLS;
            let row = (i as u32) / TILESET_PNG_COLS;
            let ox = col * TILE_SIZE;
            let oy = row * TILE_SIZE;
            let tile = &self.tiles[i];
            for py in 0..TILE_SIZE {
                for px in 0..TILE_SIZE {
                    img.set(ox + px, oy + py, tile[(py as usize) * 16 + (px as usize)]);
                }
            }
        }
        img
    }

    pub fn encode_tileset_png(&self) -> Vec<u8> {
        encode_png(&self.to_png_image())
    }

    /// Slice an imported RGBA image into 16×16 tiles row-major (up to 24 tiles).
    /// Returns the number of tiles updated.
    pub fn import_from_image(&mut self, img: &RgbaImage) -> usize {
        let cols = img.width / TILE_SIZE;
        let rows = img.height / TILE_SIZE;
        if cols == 0 || rows == 0 {
            return 0;
        }
        let mut count = 0usize;
        for row in 0..rows {
            for col in 0..cols {
                if count >= TILE_COUNT || count >= self.tiles.len() {
                    return count;
                }
                let ox = col * TILE_SIZE;
                let oy = row * TILE_SIZE;
                let mut buf = [TRANSPARENT; 256];
                for py in 0..TILE_SIZE {
                    for px in 0..TILE_SIZE {
                        buf[(py as usize) * 16 + (px as usize)] = img.get(ox + px, oy + py);
                    }
                }
                self.tiles[count] = buf;
                count += 1;
            }
        }
        count
    }

    /// Render a flattened `(map.width * 16) x (map.height * 16)` RGBA PNG image of the map.
    pub fn render_flattened_map(
        &self,
        map: &MapData,
        layer_visible: [bool; 4],
        show_collision_overlay: bool,
    ) -> RgbaImage {
        let pw = map.width * TILE_SIZE;
        let ph = map.height * TILE_SIZE;
        let bg = rgb(18, 22, 31);
        let mut img = RgbaImage::new(pw, ph, bg).unwrap_or(RgbaImage {
            width: pw,
            height: ph,
            pixels: vec![bg; (pw * ph) as usize],
        });

        for ty in 0..map.height {
            for tx in 0..map.width {
                let ox = tx * TILE_SIZE;
                let oy = ty * TILE_SIZE;
                let g_id = if layer_visible[0] { map.get_ground(tx, ty) } else { TILE_EMPTY };
                let w_id = if layer_visible[1] { map.get_wall(tx, ty) } else { TILE_EMPTY };
                let solid = show_collision_overlay && map.get_collision(tx, ty);
                let water_mask = if g_id == TILE_WATER {
                    Some(map.water_nesw_mask(tx, ty))
                } else {
                    None
                };

                for py in 0..TILE_SIZE {
                    for px in 0..TILE_SIZE {
                        let mut col = bg;
                        if g_id != TILE_EMPTY {
                            col = blend_argb(col, self.pixel(g_id, px, py));
                        }
                        if let Some(wm) = water_mask {
                            if let Some(shore) = water_shore_pixel(wm, px, py) {
                                col = blend_argb(col, shore);
                            }
                        }
                        if w_id != TILE_EMPTY {
                            col = blend_argb(col, self.pixel(w_id, px, py));
                        }
                        if solid {
                            let tint = if px == 0 || py == 0 || px == 15 || py == 15 {
                                rgba(248, 113, 113, 175)
                            } else if ((px + py) & 3) == 0 {
                                rgba(239, 68, 68, 110)
                            } else {
                                rgba(220, 38, 38, 64)
                            };
                            col = blend_argb(col, tint);
                        }
                        img.set(ox + px, oy + py, col);
                    }
                }
            }
        }

        // Draw crisp entity markers on flattened map if Entities layer is visible
        if layer_visible[3] {
            for ent in &map.entities {
                let ox = ent.x * TILE_SIZE;
                let oy = ent.y * TILE_SIZE;
                let c = ent.kind.color_rgb();
                let r = ((c >> 16) & 0xFF) as u8;
                let g = ((c >> 8) & 0xFF) as u8;
                let b = (c & 0xFF) as u8;
                let fill = rgba(r, g, b, 210);
                let border = rgba(255, 255, 255, 235);
                for py in 3..13 {
                    for px in 3..13 {
                        let edge = px == 3 || px == 12 || py == 3 || py == 12;
                        let cur = img.get(ox + px, oy + py);
                        img.set(ox + px, oy + py, blend_argb(cur, if edge { border } else { fill }));
                    }
                }
            }
        }

        img
    }
}

/// Pure-integer 4-bit NESW shoreline edge accent for water tiles bordering land.
pub fn water_shore_pixel(mask: u8, px: u32, py: u32) -> Option<u32> {
    let bank = rgba(212, 185, 134, 210);
    let foam = rgba(186, 230, 253, 180);
    if (mask & MASK_N) == 0 {
        if py == 0 { return Some(bank); }
        if py == 1 { return Some(foam); }
    }
    if (mask & MASK_S) == 0 {
        if py == 15 { return Some(bank); }
        if py == 14 { return Some(foam); }
    }
    if (mask & MASK_W) == 0 {
        if px == 0 { return Some(bank); }
        if px == 1 { return Some(foam); }
    }
    if (mask & MASK_E) == 0 {
        if px == 15 { return Some(bank); }
        if px == 14 { return Some(foam); }
    }
    None
}

// ============================================================================
// Procedural 16×16 Pixel Art Tile Generators (24 Rich RPG Tiles)
// ============================================================================

#[inline]
fn set_px(buf: &mut [u32; 256], x: i32, y: i32, col: u32) {
    if (0..16).contains(&x) && (0..16).contains(&y) {
        buf[(y as usize) * 16 + (x as usize)] = col;
    }
}

fn fill_rect(buf: &mut [u32; 256], x: i32, y: i32, w: i32, h: i32, col: u32) {
    for yy in y..(y + h) {
        for xx in x..(x + w) {
            set_px(buf, xx, yy, col);
        }
    }
}

fn fill_grass_base(buf: &mut [u32; 256], seed: u32) {
    let g_base = rgb(58, 134, 68);
    let g_dark = rgb(44, 108, 54);
    let g_hi = rgb(86, 174, 82);
    for y in 0..16u32 {
        for x in 0..16u32 {
            let h = hash2(x, y, seed) & 15;
            let c = if h == 0 || h == 1 {
                g_dark
            } else if h == 2 {
                g_hi
            } else {
                g_base
            };
            buf[(y * 16 + x) as usize] = c;
        }
    }
    // Crisp pixel grass tufts
    for &(tx, ty) in &[(3, 4), (11, 3), (6, 11), (13, 12)] {
        set_px(buf, tx, ty, g_dark);
        set_px(buf, tx, ty - 1, g_hi);
        set_px(buf, tx + 1, ty, g_dark);
    }
}

fn generate_tile(id: u8) -> [u32; 256] {
    let mut b = [TRANSPARENT; 256];
    match id {
        TILE_GRASS => {
            fill_grass_base(&mut b, 11);
        }
        TILE_FLOWERS => {
            fill_grass_base(&mut b, 23);
            let blooms: [(i32, i32, u32, u32); 3] = [
                (4, 4, rgb(244, 114, 182), rgb(254, 240, 138)),
                (11, 6, rgb(96, 165, 250), rgb(255, 255, 255)),
                (7, 12, rgb(250, 204, 21), rgb(251, 146, 60)),
            ];
            for (fx, fy, petal, center) in blooms {
                set_px(&mut b, fx, fy + 2, rgb(34, 92, 44));
                set_px(&mut b, fx - 1, fy, petal);
                set_px(&mut b, fx + 1, fy, petal);
                set_px(&mut b, fx, fy - 1, petal);
                set_px(&mut b, fx, fy + 1, petal);
                set_px(&mut b, fx, fy, center);
            }
        }
        TILE_DIRT => {
            let d_base = rgb(156, 108, 64);
            let d_dark = rgb(124, 82, 46);
            let d_hi = rgb(186, 140, 92);
            for y in 0..16u32 {
                for x in 0..16u32 {
                    let h = hash2(x, y, 37) & 15;
                    let c = match h {
                        0..=2 => d_dark,
                        3 | 4 => d_hi,
                        _ => d_base,
                    };
                    b[(y * 16 + x) as usize] = c;
                }
            }
            // Pebbles
            for &(px, py) in &[(3, 5), (10, 4), (6, 12), (12, 11)] {
                set_px(&mut b, px, py, rgb(206, 168, 120));
                set_px(&mut b, px + 1, py, rgb(104, 68, 38));
            }
        }
        TILE_COBBLE => {
            let mortar = rgb(58, 66, 78);
            fill_rect(&mut b, 0, 0, 16, 16, mortar);
            let stones: [(i32, i32, i32, i32, u32); 6] = [
                (1, 1, 6, 4, rgb(118, 128, 144)),
                (8, 1, 7, 4, rgb(132, 142, 158)),
                (0, 6, 4, 4, rgb(126, 136, 150)),
                (5, 6, 7, 4, rgb(112, 122, 138)),
                (13, 6, 3, 4, rgb(128, 138, 154)),
                (1, 11, 8, 4, rgb(130, 140, 156)),
            ];
            for (sx, sy, sw, sh, col) in stones {
                fill_rect(&mut b, sx, sy, sw, sh, col);
                fill_rect(&mut b, sx, sy, sw, 1, rgb(164, 174, 190));
                fill_rect(&mut b, sx, sy + sh - 1, sw, 1, rgb(86, 94, 108));
            }
            fill_rect(&mut b, 10, 11, 5, 4, rgb(116, 126, 142));
            fill_rect(&mut b, 10, 11, 5, 1, rgb(160, 170, 186));
        }
        TILE_WATER => {
            let w_deep = rgb(26, 96, 166);
            let w_mid = rgb(34, 122, 196);
            let w_hi = rgb(96, 196, 246);
            let w_glint = rgb(196, 238, 255);
            for y in 0..16u32 {
                for x in 0..16u32 {
                    let wave = (x + (y / 2) * 3) % 8;
                    let c = if wave == 0 || wave == 1 { w_mid } else { w_deep };
                    b[(y * 16 + x) as usize] = c;
                }
            }
            // Shimmer ripples
            for &(rx, ry) in &[(2, 3), (9, 7), (4, 12), (11, 13)] {
                set_px(&mut b, rx, ry, w_hi);
                set_px(&mut b, rx + 1, ry, w_glint);
                set_px(&mut b, rx + 2, ry, w_hi);
            }
        }
        TILE_BRIDGE => {
            let water_gap = rgb(24, 68, 118);
            let plank_a = rgb(162, 104, 54);
            let plank_b = rgb(142, 88, 44);
            let rail = rgb(110, 64, 30);
            let rail_hi = rgb(198, 142, 82);
            let nail = rgb(58, 38, 22);
            fill_rect(&mut b, 0, 0, 16, 16, water_gap);
            // Vertical planks across water
            for col in 0..4 {
                let px = col * 4;
                let col_c = if col % 2 == 0 { plank_a } else { plank_b };
                fill_rect(&mut b, px, 2, 3, 12, col_c);
                set_px(&mut b, px + 1, 4, nail);
                set_px(&mut b, px + 1, 11, nail);
            }
            // Top & bottom bridge rails
            fill_rect(&mut b, 0, 0, 16, 2, rail);
            fill_rect(&mut b, 0, 0, 16, 1, rail_hi);
            fill_rect(&mut b, 0, 14, 16, 2, rail);
            fill_rect(&mut b, 0, 14, 16, 1, rail_hi);
        }
        TILE_WALL_TOP => {
            let base = rgb(94, 108, 128);
            let hi = rgb(148, 163, 184);
            let dark = rgb(44, 54, 70);
            let inner = rgb(76, 88, 106);
            fill_rect(&mut b, 0, 0, 16, 16, base);
            fill_rect(&mut b, 0, 0, 16, 2, hi);
            fill_rect(&mut b, 0, 14, 16, 2, dark);
            fill_rect(&mut b, 0, 0, 1, 16, hi);
            fill_rect(&mut b, 15, 0, 1, 16, dark);
            fill_rect(&mut b, 3, 4, 10, 8, inner);
            fill_rect(&mut b, 3, 4, 10, 1, dark);
            fill_rect(&mut b, 8, 2, 1, 12, dark);
            fill_rect(&mut b, 2, 8, 12, 1, dark);
        }
        TILE_WALL_FRONT => {
            let mortar = rgb(34, 42, 56);
            let brick_a = rgb(86, 100, 120);
            let brick_b = rgb(74, 86, 104);
            let hi = rgb(128, 142, 162);
            let moss = rgb(58, 112, 56);
            fill_rect(&mut b, 0, 0, 16, 16, mortar);
            // 3 staggered brick courses
            let rows = [(1, 0, 4), (6, 4, 4), (11, 0, 4)];
            for (ry, off, bh) in rows {
                for i in 0..3 {
                    let bx = (i * 8 + off) - 8;
                    let c = if (i + ry) % 2 == 0 { brick_a } else { brick_b };
                    fill_rect(&mut b, bx + 1, ry, 7, bh, c);
                    fill_rect(&mut b, bx + 1, ry, 7, 1, hi);
                }
            }
            // Subtle bottom moss & shadow
            set_px(&mut b, 2, 14, moss);
            set_px(&mut b, 3, 14, moss);
            set_px(&mut b, 11, 15, moss);
            fill_rect(&mut b, 0, 15, 16, 1, rgb(22, 28, 38));
        }
        TILE_WALL_CORNER => {
            let cap = rgb(118, 132, 152);
            let hi = rgb(176, 190, 208);
            let mid = rgb(86, 98, 118);
            let dark = rgb(34, 42, 56);
            fill_rect(&mut b, 0, 0, 16, 16, dark);
            fill_rect(&mut b, 1, 1, 14, 14, cap);
            fill_rect(&mut b, 1, 1, 14, 2, hi);
            fill_rect(&mut b, 1, 1, 2, 14, hi);
            fill_rect(&mut b, 4, 4, 8, 8, mid);
            fill_rect(&mut b, 5, 5, 6, 6, cap);
            // Corner stone rivets
            for &(rx, ry) in &[(2, 2), (13, 2), (2, 13), (13, 13)] {
                set_px(&mut b, rx, ry, rgb(216, 226, 238));
            }
        }
        TILE_PINE => {
            let shadow = rgba(16, 36, 24, 150);
            let dark = rgb(20, 74, 44);
            let mid = rgb(28, 108, 58);
            let hi = rgb(62, 164, 82);
            let trunk = rgb(112, 66, 32);
            let trunk_d = rgb(78, 44, 20);
            // Ground shadow
            fill_rect(&mut b, 4, 14, 8, 2, shadow);
            // Trunk
            fill_rect(&mut b, 7, 12, 2, 3, trunk);
            set_px(&mut b, 8, 13, trunk_d);
            // 3 layered pine tiers
            let tiers = [(1, 3, 2), (4, 5, 4), (8, 5, 6)];
            for (top_y, h, half_max) in tiers {
                for dy in 0..h {
                    let half = 1 + (dy * half_max) / h.max(1);
                    for dx in -half..=half {
                        let col = if dx < 0 { hi } else if dx > half - 2 { dark } else { mid };
                        set_px(&mut b, 7 + dx, top_y + dy, col);
                    }
                }
            }
            set_px(&mut b, 7, 0, hi);
        }
        TILE_BUSH => {
            let shadow = rgba(16, 36, 24, 140);
            let dark = rgb(22, 92, 46);
            let mid = rgb(38, 138, 66);
            let hi = rgb(104, 204, 106);
            let berry = rgb(239, 68, 68);
            fill_rect(&mut b, 3, 13, 10, 2, shadow);
            fill_rect(&mut b, 3, 5, 10, 8, dark);
            fill_rect(&mut b, 2, 7, 12, 5, mid);
            fill_rect(&mut b, 4, 4, 8, 6, mid);
            fill_rect(&mut b, 4, 5, 4, 3, hi);
            fill_rect(&mut b, 9, 6, 2, 2, hi);
            set_px(&mut b, 5, 9, berry);
            set_px(&mut b, 10, 8, berry);
            set_px(&mut b, 8, 11, berry);
        }
        TILE_WOOD_FLOOR => {
            let p1 = rgb(146, 94, 50);
            let p2 = rgb(132, 82, 42);
            let seam = rgb(88, 52, 24);
            let hi = rgb(174, 120, 68);
            for y in 0..16i32 {
                let plank = y / 4;
                let base = if plank % 2 == 0 { p1 } else { p2 };
                for x in 0..16i32 {
                    let col = if y % 4 == 3 {
                        seam
                    } else if y % 4 == 0 {
                        hi
                    } else {
                        base
                    };
                    set_px(&mut b, x, y, col);
                }
                let joint = if plank % 2 == 0 { 6 } else { 12 };
                fill_rect(&mut b, joint, plank * 4, 1, 4, seam);
                set_px(&mut b, (joint + 2) % 16, plank * 4 + 2, seam);
            }
        }
        TILE_DOOR => {
            let frame = rgb(100, 114, 134);
            let frame_d = rgb(52, 62, 78);
            let wood = rgb(124, 66, 28);
            let wood_hi = rgb(156, 90, 42);
            let iron = rgb(44, 52, 66);
            let gold = rgb(250, 204, 21);
            // Stone archway
            fill_rect(&mut b, 2, 2, 12, 14, frame);
            fill_rect(&mut b, 4, 1, 8, 2, frame);
            fill_rect(&mut b, 2, 14, 12, 2, frame_d);
            // Oak door planks
            fill_rect(&mut b, 4, 3, 8, 12, wood);
            fill_rect(&mut b, 5, 3, 2, 12, wood_hi);
            fill_rect(&mut b, 9, 3, 2, 12, wood_hi);
            // Iron cross straps & gold handle
            fill_rect(&mut b, 4, 5, 8, 2, iron);
            fill_rect(&mut b, 4, 11, 8, 2, iron);
            set_px(&mut b, 10, 8, gold);
            set_px(&mut b, 10, 9, gold);
        }
        TILE_CHEST => {
            let shadow = rgba(15, 20, 30, 145);
            let wood = rgb(148, 76, 26);
            let wood_hi = rgb(186, 106, 44);
            let gold = rgb(245, 180, 28);
            let gold_hi = rgb(254, 240, 138);
            let dark = rgb(48, 26, 14);
            fill_rect(&mut b, 2, 13, 12, 2, shadow);
            fill_rect(&mut b, 2, 4, 12, 10, dark);
            fill_rect(&mut b, 3, 5, 10, 3, wood_hi);
            fill_rect(&mut b, 3, 9, 10, 4, wood);
            // Gold trim bands
            fill_rect(&mut b, 2, 4, 12, 1, gold);
            fill_rect(&mut b, 2, 8, 12, 1, gold);
            fill_rect(&mut b, 2, 13, 12, 1, gold);
            fill_rect(&mut b, 3, 5, 1, 8, gold);
            fill_rect(&mut b, 12, 5, 1, 8, gold);
            // Clasp
            fill_rect(&mut b, 7, 7, 2, 3, gold_hi);
            set_px(&mut b, 7, 9, dark);
        }
        TILE_TORCH => {
            // Soft amber radial glow halo
            for y in 1..11i32 {
                for x in 3..13i32 {
                    let dx = x - 7;
                    let dy = y - 5;
                    let d2 = dx * dx + dy * dy;
                    if d2 <= 20 {
                        let a = if d2 <= 8 { 95 } else { 42 };
                        set_px(&mut b, x, y, rgba(251, 146, 60, a));
                    }
                }
            }
            // Iron sconce & handle
            fill_rect(&mut b, 7, 8, 2, 7, rgb(120, 68, 32));
            fill_rect(&mut b, 6, 7, 4, 2, rgb(64, 74, 92));
            fill_rect(&mut b, 5, 12, 6, 2, rgb(48, 56, 70));
            // Glowing pixel flame
            fill_rect(&mut b, 6, 4, 4, 3, rgb(249, 115, 22));
            fill_rect(&mut b, 7, 2, 2, 2, rgb(249, 115, 22));
            fill_rect(&mut b, 7, 4, 2, 3, rgb(250, 204, 21));
            set_px(&mut b, 7, 5, rgb(254, 249, 195));
            set_px(&mut b, 8, 5, rgb(254, 249, 195));
        }
        TILE_STAIRS => {
            let rail = rgb(78, 90, 108);
            fill_rect(&mut b, 0, 0, 16, 16, rail);
            let steps = [
                (1, 3, rgb(156, 168, 186), rgb(100, 112, 130)),
                (4, 3, rgb(126, 138, 156), rgb(76, 86, 104)),
                (7, 3, rgb(94, 106, 124), rgb(52, 60, 76)),
                (10, 3, rgb(64, 74, 92), rgb(34, 40, 54)),
                (13, 3, rgb(36, 44, 58), rgb(18, 24, 34)),
            ];
            for (sy, sh, top_c, drop_c) in steps {
                fill_rect(&mut b, 2, sy, 12, sh - 1, top_c);
                fill_rect(&mut b, 2, sy + sh - 1, 12, 1, drop_c);
            }
        }
        TILE_SPIKES => {
            let base = rgb(44, 52, 66);
            let steel = rgb(148, 163, 184);
            let shine = rgb(226, 232, 240);
            let tip = rgb(220, 38, 38);
            for &(sx, sy) in &[(3, 4), (10, 4), (3, 11), (10, 11)] {
                fill_rect(&mut b, sx - 1, sy + 2, 4, 2, base);
                fill_rect(&mut b, sx, sy, 2, 3, steel);
                set_px(&mut b, sx, sy, shine);
                set_px(&mut b, sx, sy - 1, tip);
                set_px(&mut b, sx + 1, sy - 1, shine);
            }
        }
        TILE_LAVA => {
            let crust = rgb(124, 42, 18);
            let magma = rgb(224, 82, 18);
            let hot = rgb(250, 180, 28);
            let core = rgb(254, 240, 138);
            for y in 0..16u32 {
                for x in 0..16u32 {
                    let v = (x * 3 + y * 5 + (hash2(x / 2, y / 2, 91) & 3)) % 12;
                    let c = match v {
                        0 => core,
                        1 | 2 => hot,
                        3..=6 => magma,
                        _ => crust,
                    };
                    b[(y * 16 + x) as usize] = c;
                }
            }
        }
        TILE_CLIFF => {
            let grass = rgb(62, 140, 72);
            let lip = rgb(44, 102, 52);
            let rock_hi = rgb(128, 96, 68);
            let rock = rgb(98, 72, 50);
            let rock_d = rgb(62, 44, 30);
            fill_rect(&mut b, 0, 0, 16, 3, grass);
            fill_rect(&mut b, 0, 3, 16, 1, lip);
            fill_rect(&mut b, 0, 4, 16, 12, rock);
            for x in (0..16).step_by(4) {
                fill_rect(&mut b, x, 4, 3, 4, rock_hi);
                fill_rect(&mut b, x + 1, 9, 2, 5, rock_d);
            }
            fill_rect(&mut b, 0, 14, 16, 2, rgb(42, 30, 22));
        }
        TILE_FENCE => {
            let wood = rgb(156, 102, 54);
            let dark = rgb(96, 58, 28);
            let hi = rgb(206, 154, 96);
            // Horizontal rails
            fill_rect(&mut b, 0, 6, 16, 2, wood);
            fill_rect(&mut b, 0, 11, 16, 2, dark);
            // 3 vertical fence posts
            for &px in &[2, 7, 12] {
                fill_rect(&mut b, px, 3, 2, 12, wood);
                set_px(&mut b, px, 3, hi);
                set_px(&mut b, px + 1, 14, dark);
            }
        }
        TILE_CRYSTAL => {
            let shadow = rgba(16, 20, 42, 140);
            let deep = rgb(126, 34, 206);
            let cyan = rgb(6, 182, 212);
            let glow = rgb(103, 232, 249);
            let sparkle = rgb(255, 255, 255);
            fill_rect(&mut b, 4, 13, 8, 2, shadow);
            // Center shard
            fill_rect(&mut b, 6, 3, 4, 10, cyan);
            fill_rect(&mut b, 7, 2, 2, 9, glow);
            set_px(&mut b, 7, 3, sparkle);
            // Left violet shard
            fill_rect(&mut b, 3, 7, 3, 6, deep);
            set_px(&mut b, 4, 6, rgb(192, 132, 252));
            // Right shard
            fill_rect(&mut b, 10, 6, 3, 7, deep);
            set_px(&mut b, 11, 5, glow);
        }
        TILE_CRATE => {
            let dark = rgb(68, 38, 18);
            let frame = rgb(124, 74, 34);
            let face = rgb(164, 108, 56);
            let hi = rgb(198, 144, 86);
            fill_rect(&mut b, 2, 2, 12, 12, dark);
            fill_rect(&mut b, 3, 3, 10, 10, frame);
            fill_rect(&mut b, 4, 4, 8, 8, face);
            fill_rect(&mut b, 3, 3, 10, 1, hi);
            // Diagonal cross brace
            for i in 0..8 {
                set_px(&mut b, 4 + i, 4 + i, frame);
                set_px(&mut b, 11 - i, 4 + i, frame);
            }
        }
        TILE_ROOF_RED => {
            let base = rgb(186, 38, 38);
            let dark = rgb(128, 24, 28);
            let hi = rgb(238, 92, 82);
            fill_rect(&mut b, 0, 0, 16, 16, base);
            for row in 0..4 {
                let ry = row * 4;
                let off = if row % 2 == 0 { 0 } else { 2 };
                fill_rect(&mut b, 0, ry, 16, 1, hi);
                fill_rect(&mut b, 0, ry + 3, 16, 1, dark);
                for x in (off..16).step_by(4) {
                    fill_rect(&mut b, x, ry, 1, 4, dark);
                }
            }
        }
        TILE_ROOF_BLUE => {
            let base = rgb(36, 86, 188);
            let dark = rgb(24, 52, 128);
            let hi = rgb(96, 165, 250);
            fill_rect(&mut b, 0, 0, 16, 16, base);
            for row in 0..4 {
                let ry = row * 4;
                let off = if row % 2 == 0 { 0 } else { 2 };
                fill_rect(&mut b, 0, ry, 16, 1, hi);
                fill_rect(&mut b, 0, ry + 3, 16, 1, dark);
                for x in (off..16).step_by(4) {
                    fill_rect(&mut b, x, ry, 1, 4, dark);
                }
            }
        }
        _ => {}
    }
    b
}
