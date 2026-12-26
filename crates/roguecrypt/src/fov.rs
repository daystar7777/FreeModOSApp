//! RogueCrypt — Pure-integer Bresenham raycast Field-of-View (FOV) & warm torchlight attenuation.

use crate::model::{in_bounds, map_idx, Tile, MAP_H, MAP_LEN, MAP_W};

pub const FOV_RADIUS: i32 = 7;
pub const FOV_RADIUS_SQ: i32 = 56; // Soft circular radius ~7.48 tiles

/// Check unobstructed line of sight from `(x0, y0)` to `(x1, y1)`.
/// The start tile and target tile themselves do not block LOS (so walls/doors at target are visible).
pub fn has_los(tiles: &[Tile], x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
    if !in_bounds(x0, y0) || !in_bounds(x1, y1) {
        return false;
    }
    if x0 == x1 && y0 == y1 {
        return true;
    }
    if bresenham_clear(tiles, x0, y0, x1, y1, false) {
        return true;
    }
    // Dual tie-breaker prevents diagonal asymmetry around pillars/doorways
    bresenham_clear(tiles, x0, y0, x1, y1, true)
}

fn bresenham_clear(tiles: &[Tile], x0: i32, y0: i32, x1: i32, y1: i32, bias_y: bool) -> bool {
    let dx = (x1 - x0).abs();
    let dy = (y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx - dy;
    let mut x = x0;
    let mut y = y0;

    for _ in 0..(MAP_W + MAP_H) {
        if x == x1 && y == y1 {
            return true;
        }
        if (x != x0 || y != y0) && tiles[map_idx(x, y)].is_opaque() {
            return false;
        }
        let e2 = err * 2;
        if bias_y {
            if e2 < dx {
                err += dx;
                y += sy;
            } else if e2 > -dy {
                err -= dy;
                x += sx;
            }
        } else if e2 > -dy {
            err -= dy;
            x += sx;
        } else if e2 < dx {
            err += dx;
            y += sy;
        }
    }
    false
}

/// Recompute visibility, explored fog-of-war, and pure-integer torchlight intensity (`0..=255`).
pub fn compute_fov(
    tiles: &[Tile],
    origin_x: i32,
    origin_y: i32,
    turn: u32,
    visible: &mut [bool],
    explored: &mut [bool],
    light: &mut [u8],
) {
    debug_assert_eq!(tiles.len(), MAP_LEN);
    debug_assert_eq!(visible.len(), MAP_LEN);
    debug_assert_eq!(explored.len(), MAP_LEN);
    debug_assert_eq!(light.len(), MAP_LEN);

    for i in 0..MAP_LEN {
        visible[i] = false;
        light[i] = 0;
    }

    if !in_bounds(origin_x, origin_y) {
        return;
    }

    // Subtle deterministic integer torch flicker (+/- 6 intensity)
    let flicker: i32 = match turn % 4 {
        0 => 0,
        1 => 5,
        2 => -4,
        _ => 2,
    };

    let min_x = (origin_x - FOV_RADIUS - 1).max(0);
    let max_x = (origin_x + FOV_RADIUS + 1).min(MAP_W as i32 - 1);
    let min_y = (origin_y - FOV_RADIUS - 1).max(0);
    let max_y = (origin_y + FOV_RADIUS + 1).min(MAP_H as i32 - 1);

    for ty in min_y..=max_y {
        for tx in min_x..=max_x {
            let dx = tx - origin_x;
            let dy = ty - origin_y;
            let dist_sq = dx * dx + dy * dy;
            if dist_sq > FOV_RADIUS_SQ {
                continue;
            }
            if has_los(tiles, origin_x, origin_y, tx, ty) {
                let idx = map_idx(tx, ty);
                visible[idx] = true;
                explored[idx] = true;
                let base = 255 - (dist_sq * 3).min(156);
                let l = (base + flicker).clamp(88, 255) as u8;
                light[idx] = l;
            }
        }
    }
}
