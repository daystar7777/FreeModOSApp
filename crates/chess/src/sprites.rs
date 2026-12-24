//! High-clarity 24x24 Staunton chess piece pixel-art sprites rendered at integer
//! 2x (48x48 on the board) and 1x/mini (12x12 in captured-piece trays), zero-float.

use crate::engine::{Piece, PieceKind, Side};
use gui_core::{Color, Rect, SurfaceMut};

// Pixel palette legend:
//   '.' = transparent
//   '#' = crisp dark outline (or rim contour)
//   'F' = primary piece body fill
//   'H' = specular highlight / light accent
//   'S' = sculpted shadow / inner detail line

const KING_24: [&[u8; 24]; 24] = [
    b"...........##...........",
    b"..........#HF#..........",
    b"........###HF###........",
    b".......#HHFFFFSS#.......",
    b"........###FS###........",
    b"..........#FS#..........",
    b".....####.#FS#.####.....",
    b"....#HHFF##FS##FFSS#....",
    b"...#HFFFFF#HF#FFFFSS#...",
    b"...#HFFFFF#HF#FFFFSS#...",
    b"....#FFFFF#FS#FFFSS#....",
    b"....#HFFFF#FS#FFFSS#....",
    b".....#HFFFFFFFFFSS#.....",
    b".....#SSSSSSSSSSSS#.....",
    b"......#HHHHHHHHHH#......",
    b"......#HFFFFFFFFS#......",
    b"......#HFFFFFFFFS#......",
    b".....#HHFFFFFFFFSS#.....",
    b".....#SSSSSSSSSSSS#.....",
    b"....#HHHHHHHHHHHHHH#....",
    b"....#HFFFFFFFFFFFFS#....",
    b"...#HHFFFFFFFFFFFFSS#...",
    b"...##################...",
    b"........................",
];

const QUEEN_24: [&[u8; 24]; 24] = [
    b"........................",
    b"...........##...........",
    b".....##...#HF#...##.....",
    b"..##.#H#..#FS#..#S#.##..",
    b".#HF#.##..#FF#..##.#FS#.",
    b"..##.#HF#.#FF#.#FS#.##..",
    b"...#H#FF#.#FF#.#FF#S#...",
    b"...#HFFF#.#HF#.#FFFS#...",
    b"....#HFFF##HF##FFFS#....",
    b"....#HFFFF#HF#FFFFS#....",
    b"....#HFFFFFFFFFFFFS#....",
    b".....#HFFFFFFFFFFS#.....",
    b".....#HFFFFFFFFFFS#.....",
    b".....#SSSSSSSSSSSS#.....",
    b"......#HHHHHHHHHH#......",
    b"......#HFFFFFFFFS#......",
    b"......#HFFFFFFFFS#......",
    b".....#HHFFFFFFFFSS#.....",
    b".....#SSSSSSSSSSSS#.....",
    b"....#HHHHHHHHHHHHHH#....",
    b"....#HFFFFFFFFFFFFS#....",
    b"...#HHFFFFFFFFFFFFSS#...",
    b"...##################...",
    b"........................",
];

const ROOK_24: [&[u8; 24]; 24] = [
    b"........................",
    b"........................",
    b"........................",
    b"....####..####..####....",
    b"....#HF#..#HF#..#FS#....",
    b"....#HF####HF####FS#....",
    b"....#HHFFFFFFFFFFSS#....",
    b"....#HHFFFFFFFFFFSS#....",
    b".....#SSSSSSSSSSSS#.....",
    b"......#HHHHHHHHHH#......",
    b"......#HFFFFFFFFS#......",
    b"......#HFFFFFFFFS#......",
    b"......#HFFFFFFFFS#......",
    b"......#HFFFFFFFFS#......",
    b"......#HFFFFFFFFS#......",
    b"......#HFFFFFFFFS#......",
    b".....#HHFFFFFFFFSS#.....",
    b".....#HHFFFFFFFFSS#.....",
    b".....#SSSSSSSSSSSS#.....",
    b"....#HHHHHHHHHHHHHH#....",
    b"....#HFFFFFFFFFFFFS#....",
    b"...#HHFFFFFFFFFFFFSS#...",
    b"...##################...",
    b"........................",
];

const BISHOP_24: [&[u8; 24]; 24] = [
    b"........................",
    b"..........####..........",
    b".........#HHFS#.........",
    b"..........####..........",
    b".........#HHFS#.........",
    b"........#HFFFFS#........",
    b".......#HHFFFFSS#.......",
    b"......#HHFFF#FFSS#......",
    b"......#HFFF#SFFSS#......",
    b"......#HFF#SFFFSS#......",
    b"......#HFFFF###SS#......",
    b".......#HFFFFFFS#.......",
    b"........#HFFFFS#........",
    b".......#SSSSSSSS#.......",
    b".......#HHHHHHHH#.......",
    b".......#HFFFFFFS#.......",
    b"......#HHFFFFFFSS#......",
    b".....#HHFFFFFFFFSS#.....",
    b".....#SSSSSSSSSSSS#.....",
    b"....#HHHHHHHHHHHHHH#....",
    b"....#HFFFFFFFFFFFFS#....",
    b"...#HHFFFFFFFFFFFFSS#...",
    b"...##################...",
    b"........................",
];

const KNIGHT_24: [&[u8; 24]; 24] = [
    b"........................",
    b".........##..##.........",
    b"........#HF##HF#........",
    b"........#HFFFFS#........",
    b".......#HHFFFFSS#.......",
    b"......#HHFF#FFFSS#......",
    b".....#HHFF#HFFFFSS#.....",
    b"....#HHFFFFFFFFFFSS#....",
    b"...#HHFFFFFFFFFFFSSS#...",
    b"..#HFFF#FFFFFFFFFSSS#...",
    b"..#HFFFFFFFFFFFFFSSS#...",
    b"...######HFFFFFFFSSS#...",
    b".......#HHFFFFFFFSSS#...",
    b"......#HHFFFFFFFFSSS#...",
    b".....#HHFFFFFFFFFSSS#...",
    b".....#HFFFFFFFFFFSSS#...",
    b".....#HFFFFFFFFFFSSS#...",
    b".....#HFFFFFFFFFFFSS#...",
    b".....#SSSSSSSSSSSSSS#...",
    b"....#HHHHHHHHHHHHHHHH#..",
    b"....#HFFFFFFFFFFFFFFS#..",
    b"...#HHFFFFFFFFFFFFFFSS#.",
    b"...####################.",
    b"........................",
];

const PAWN_24: [&[u8; 24]; 24] = [
    b"........................",
    b"........................",
    b"........................",
    b"........................",
    b"........................",
    b".........######.........",
    b"........#HHFFFS#........",
    b".......#HHFFFFSS#.......",
    b".......#HFFFFFFS#.......",
    b".......#HFFFFFFS#.......",
    b"........#HFFFFS#........",
    b".........######.........",
    b".......#HHHHHHHH#.......",
    b".......#SSSSSSSS#.......",
    b"........#HFFFFS#........",
    b"........#HFFFFS#........",
    b".......#HHFFFFSS#.......",
    b"......#HHFFFFFFSS#......",
    b"......#SSSSSSSSSS#......",
    b".....#HHHHHHHHHHHH#.....",
    b".....#HFFFFFFFFFFS#.....",
    b"....#HHFFFFFFFFFFSS#....",
    b"....################....",
    b"........................",
];

fn sprite_for(kind: PieceKind) -> &'static [&'static [u8; 24]; 24] {
    match kind {
        PieceKind::King => &KING_24,
        PieceKind::Queen => &QUEEN_24,
        PieceKind::Rook => &ROOK_24,
        PieceKind::Bishop => &BISHOP_24,
        PieceKind::Knight => &KNIGHT_24,
        PieceKind::Pawn => &PAWN_24,
    }
}

struct PiecePalette {
    outline: Color,
    fill: Color,
    highlight: Color,
    shadow: Color,
    rim_halo: Option<Color>,
}

fn palette_for(side: Side) -> PiecePalette {
    match side {
        Side::White => PiecePalette {
            outline: Color::rgb(26, 30, 38),
            fill: Color::rgb(245, 240, 228),
            highlight: Color::rgb(255, 255, 252),
            shadow: Color::rgb(198, 187, 168),
            rim_halo: None,
        },
        Side::Black => PiecePalette {
            outline: Color::rgb(12, 15, 22),
            fill: Color::rgb(34, 41, 56),
            highlight: Color::rgb(120, 140, 170),
            shadow: Color::rgb(68, 82, 106),
            rim_halo: Some(Color::rgb(210, 220, 236)),
        },
    }
}

/// Draws a full-size 48x48 Staunton piece centered inside `square_rect` with a subtle
/// soft ground shadow and crisp contrast on both light and dark squares.
pub fn draw_piece_large(surf: &mut SurfaceMut<'_>, rect: Rect, piece: Piece) {
    let grid = sprite_for(piece.kind);
    let pal = palette_for(piece.side);
    let ox = rect.left + (rect.width() - 48) / 2;
    let oy = rect.top + (rect.height() - 48) / 2;
    let clip = rect.intersect(surf.bounds());
    if clip.is_empty() {
        return;
    }

    // Soft translucent drop shadow offset (+2, +2)
    for (ry, row) in grid.iter().enumerate() {
        let py = oy + (ry as i32) * 2 + 2;
        for (rx, &cell) in row.iter().enumerate() {
            if cell != b'.' {
                let px = ox + (rx as i32) * 2 + 2;
                surf.fill_rect_alpha(Rect::from_xywh(px, py, 2, 2).intersect(clip), Color::rgb(10, 14, 22), 75);
            }
        }
    }

    // Subtle light outer rim for Black pieces so silhouette stays sharp on dark squares
    if let Some(halo) = pal.rim_halo {
        for (ry, row) in grid.iter().enumerate() {
            for (rx, &cell) in row.iter().enumerate() {
                if cell != b'#' {
                    continue;
                }
                let px = ox + (rx as i32) * 2;
                let py = oy + (ry as i32) * 2;
                for (dx, dy) in [(-1, 0), (2, 0), (0, -1), (0, 2)] {
                    surf.blend_pixel(px + dx, py + dy, halo, 55);
                }
            }
        }
    }

    // Main 2x crisp sprite
    for (ry, row) in grid.iter().enumerate() {
        let py = oy + (ry as i32) * 2;
        for (rx, &cell) in row.iter().enumerate() {
            let color = match cell {
                b'#' => pal.outline,
                b'F' => pal.fill,
                b'H' => pal.highlight,
                b'S' => pal.shadow,
                _ => continue,
            };
            let px = ox + (rx as i32) * 2;
            surf.fill_rect(Rect::from_xywh(px, py, 2, 2).intersect(clip), color);
        }
    }
}

/// Draws a compact 12x12 mini silhouette (2x2 downsampled from 24x24) for the captured-piece tray.
pub fn draw_piece_mini(surf: &mut SurfaceMut<'_>, x: i32, y: i32, piece: Piece, clip: Rect) {
    let grid = sprite_for(piece.kind);
    let pal = palette_for(piece.side);
    let clip = clip.intersect(surf.bounds());
    if clip.is_empty() {
        return;
    }
    for my in 0..12 {
        let py = y + my as i32;
        if py < clip.top || py >= clip.bottom {
            continue;
        }
        for mx in 0..12 {
            let px = x + mx as i32;
            if px < clip.left || px >= clip.right {
                continue;
            }
            // Pick highest-priority pixel in the 2x2 block: F/H > S > #
            let samples = [
                grid[my * 2][mx * 2],
                grid[my * 2][mx * 2 + 1],
                grid[my * 2 + 1][mx * 2],
                grid[my * 2 + 1][mx * 2 + 1],
            ];
            let chosen = if samples.contains(&b'H') {
                Some(pal.highlight)
            } else if samples.contains(&b'F') {
                Some(pal.fill)
            } else if samples.contains(&b'S') {
                Some(pal.shadow)
            } else if samples.contains(&b'#') {
                Some(if piece.side == Side::Black {
                    Color::rgb(155, 170, 195)
                } else {
                    pal.outline
                })
            } else {
                None
            };
            if let Some(c) = chosen {
                surf.put_rgb(px, py, c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use gui_core::PixelFormat;

    #[test]
    fn all_piece_sprites_render_nonzero_pixels_cleanly() {
        let mut buf = vec![0u8; 54 * 54 * 4];
        for side in [Side::White, Side::Black] {
            for kind in [
                PieceKind::King,
                PieceKind::Queen,
                PieceKind::Rook,
                PieceKind::Bishop,
                PieceKind::Knight,
                PieceKind::Pawn,
            ] {
                buf.fill(0);
                let mut surf = SurfaceMut::new(54, 54, 54 * 4, PixelFormat::Bgrx, &mut buf).unwrap();
                draw_piece_large(&mut surf, Rect::from_xywh(0, 0, 54, 54), Piece::new(side, kind));
                let lit = buf.chunks_exact(4).filter(|px| px[0] | px[1] | px[2] != 0).count();
                assert!(lit > 400, "piece {side:?} {kind:?} rendered too few pixels: {lit}");
            }
        }
        // Verify mini captured-piece icon rendering too
        buf.fill(0);
        let mut surf = SurfaceMut::new(54, 54, 54 * 4, PixelFormat::Bgrx, &mut buf).unwrap();
        let bounds = surf.bounds();
        draw_piece_mini(&mut surf, 4, 4, Piece::new(Side::White, PieceKind::Queen), bounds);
        let mini_lit = buf.chunks_exact(4).filter(|px| px[0] | px[1] | px[2] != 0).count();
        assert!(mini_lit > 40);
    }
}
