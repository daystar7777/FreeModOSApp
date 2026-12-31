//! Pure integer Bruls-Huizing-van Wijk squarified treemap layout engine + 3D cushion shading.
//! Zero floating-point operations: safe, deterministic, and fast on bare-metal x86_64.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use crate::scanner::{ext_color, DiskTree};
use alloc::vec::Vec;
use gui_core::{Color, Rect};

/// Maximum hierarchical directory nesting depth rendered inside the treemap canvas.
pub const MAX_TREEMAP_DEPTH: u8 = 4;

/// A single rendered leaf tile (individual file or collapsed tiny directory) in the treemap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreemapTile {
    pub node_id: usize,
    pub parent_dir_id: usize,
    pub rect: Rect,
    pub parent_rect: Rect,
    pub color: Color,
    pub depth: u8,
    pub is_dir_summary: bool,
}

/// Visual folder grouping frame drawn around subdirectories in the treemap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderFrame {
    pub node_id: usize,
    pub rect: Rect,
    pub depth: u8,
}

/// Complete computed treemap layout for a given root node and canvas rectangle.
#[derive(Debug, Clone, Default)]
pub struct TreemapLayout {
    pub bounds: Rect,
    pub root_id: usize,
    pub tiles: Vec<TreemapTile>,
    pub frames: Vec<FolderFrame>,
}

impl TreemapLayout {
    /// Compute the squarified hierarchical treemap for `root_id` within `bounds`
    /// using default `MAX_TREEMAP_DEPTH`.
    #[cfg(test)]
    pub fn compute(tree: &DiskTree, root_id: usize, bounds: Rect) -> Self {
        Self::compute_with_depth(tree, root_id, bounds, MAX_TREEMAP_DEPTH)
    }

    /// Compute the squarified hierarchical treemap with a configurable nesting depth (`1..=6`).
    pub fn compute_with_depth(
        tree: &DiskTree,
        root_id: usize,
        bounds: Rect,
        max_depth: u8,
    ) -> Self {
        let mut out = Self {
            bounds,
            root_id,
            tiles: Vec::new(),
            frames: Vec::new(),
        };
        if bounds.width() <= 0 || bounds.height() <= 0 {
            return out;
        }
        let Some(root) = tree.get(root_id) else {
            return out;
        };
        if root.total_size == 0 {
            return out;
        }
        if !root.is_dir {
            out.tiles.push(TreemapTile {
                node_id: root_id,
                parent_dir_id: root.parent.unwrap_or(root_id),
                rect: bounds,
                parent_rect: bounds,
                color: ext_color(&root.ext),
                depth: 0,
                is_dir_summary: false,
            });
            return out;
        }

        let depth_cap = max_depth.clamp(1, 6);
        layout_directory(tree, root_id, bounds, 0, depth_cap, &mut out);
        out
    }

    /// Hit-test a local window coordinate `(x, y)` against computed leaf tiles.
    pub fn hit_test(&self, x: i32, y: i32) -> Option<usize> {
        if !self.bounds.contains_point(x, y) {
            return None;
        }
        for tile in &self.tiles {
            if tile.rect.contains_point(x, y) {
                return Some(tile.node_id);
            }
        }
        // Fallback: if point fell on a 1px folder frame gap, return the deepest enclosing frame.
        let mut best: Option<(u8, usize)> = None;
        for f in &self.frames {
            if f.rect.contains_point(x, y) {
                match best {
                    None => best = Some((f.depth, f.node_id)),
                    Some((d, _)) if f.depth >= d => best = Some((f.depth, f.node_id)),
                    _ => {}
                }
            }
        }
        best.map(|(_, id)| id)
    }

    /// Find the tile rect for a given node_id, or the folder frame rect if it's a directory.
    pub fn rect_for_node(&self, node_id: usize) -> Option<Rect> {
        if node_id == self.root_id {
            return Some(self.bounds);
        }
        if let Some(tile) = self.tiles.iter().find(|t| t.node_id == node_id) {
            return Some(tile.rect);
        }
        if let Some(frame) = self.frames.iter().find(|f| f.node_id == node_id) {
            return Some(frame.rect);
        }
        None
    }
}

fn layout_directory(
    tree: &DiskTree,
    dir_id: usize,
    rect: Rect,
    depth: u8,
    max_depth: u8,
    out: &mut TreemapLayout,
) {
    if rect.width() <= 0 || rect.height() <= 0 {
        return;
    }
    let Some(dir) = tree.get(dir_id) else {
        return;
    };

    // Gather non-zero children (already sorted descending by `total_size` in `DiskTree::finalize`).
    let mut items: Vec<(usize, u64)> = Vec::with_capacity(dir.children.len());
    for &cid in &dir.children {
        if let Some(child) = tree.get(cid) {
            if child.total_size > 0 {
                items.push((cid, child.total_size));
            }
        }
    }
    if items.is_empty() {
        return;
    }

    // Ensure descending sort in case caller modified tree without finalizing.
    items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let rects = squarify_items(&items, rect);
    for (cid, child_rect) in rects {
        if child_rect.width() <= 0 || child_rect.height() <= 0 {
            continue;
        }
        let Some(child) = tree.get(cid) else {
            continue;
        };
        if child.is_dir {
            out.frames.push(FolderFrame {
                node_id: cid,
                rect: child_rect,
                depth: depth.saturating_add(1),
            });
            let can_recurse = depth < max_depth
                && !child.children.is_empty()
                && child_rect.width() >= 6
                && child_rect.height() >= 6;
            if can_recurse {
                // Crisp 1px folder inset when roomy so nested folder boundaries read cleanly.
                let inner = if child_rect.width() >= 14 && child_rect.height() >= 14 {
                    Rect::new(
                        child_rect.left + 1,
                        child_rect.top + 1,
                        child_rect.right - 1,
                        child_rect.bottom - 1,
                    )
                } else {
                    child_rect
                };
                layout_directory(tree, cid, inner, depth.saturating_add(1), max_depth, out);
            } else {
                // Collapsed tiny folder tile colored by dominant child extension (or teal fallback).
                let col = dominant_dir_color(tree, cid);
                out.tiles.push(TreemapTile {
                    node_id: cid,
                    parent_dir_id: dir_id,
                    rect: child_rect,
                    parent_rect: rect,
                    color: col,
                    depth: depth.saturating_add(1),
                    is_dir_summary: true,
                });
            }
        } else {
            out.tiles.push(TreemapTile {
                node_id: cid,
                parent_dir_id: dir_id,
                rect: child_rect,
                parent_rect: rect,
                color: ext_color(&child.ext),
                depth: depth.saturating_add(1),
                is_dir_summary: false,
            });
        }
    }
}

fn dominant_dir_color(tree: &DiskTree, dir_id: usize) -> Color {
    let mut cur = dir_id;
    for _ in 0..8 {
        let Some(node) = tree.get(cur) else {
            break;
        };
        if !node.is_dir {
            return ext_color(&node.ext);
        }
        if let Some(&first) = node.children.first() {
            cur = first;
        } else {
            break;
        }
    }
    Color::rgb(20, 184, 166)
}

/// Core pure-integer **Bruls-Huizing-van Wijk Squarified Treemap** partitioner.
///
/// Takes `(id, weight)` items sorted descending by `weight > 0` and partitions `bounds`
/// without overlap, minimizing worst-case rectangle aspect ratios.
pub fn squarify_items(items: &[(usize, u64)], bounds: Rect) -> Vec<(usize, Rect)> {
    let mut result = Vec::with_capacity(items.len());
    if items.is_empty() || bounds.width() <= 0 || bounds.height() <= 0 {
        return result;
    }

    // Normalize weights to <= 2^30 so squared sums never overflow u128 even for exabyte values.
    let raw_total: u128 = items.iter().map(|&(_, w)| w as u128).sum();
    if raw_total == 0 {
        return result;
    }
    let shift: u32 = if raw_total > (1u128 << 30) {
        let mut s = 0u32;
        while (raw_total >> s) > (1u128 << 30) && s < 63 {
            s += 1;
        }
        s
    } else {
        0
    };

    let norm: Vec<(usize, u64)> = items
        .iter()
        .map(|&(id, w)| {
            let scaled = (w >> shift).max(1);
            (id, scaled)
        })
        .collect();
    let mut rem_total: u64 = norm.iter().map(|&(_, w)| w).sum();
    let mut rem = bounds;
    let mut idx = 0usize;

    while idx < norm.len() && rem.width() > 0 && rem.height() > 0 && rem_total > 0 {
        let w = rem.width() as u64;
        let h = rem.height() as u64;
        let short_side = w.min(h);
        let long_side = w.max(h);

        // Start a new row with the largest remaining item.
        let start = idx;
        let mut row_sum = norm[idx].1;
        let row_max = norm[idx].1;
        let mut row_min = norm[idx].1;
        let mut best_worst = worst_aspect_x1000(row_sum, row_max, row_min, rem_total, short_side, long_side);
        idx += 1;

        // Greedily add items to the current strip while the worst aspect ratio improves or holds.
        while idx < norm.len() {
            let cand_w = norm[idx].1;
            let new_sum = row_sum.saturating_add(cand_w);
            let new_min = row_min.min(cand_w);
            let cand_worst =
                worst_aspect_x1000(new_sum, row_max, new_min, rem_total, short_side, long_side);
            if cand_worst <= best_worst {
                row_sum = new_sum;
                row_min = new_min;
                best_worst = cand_worst;
                idx += 1;
            } else {
                break;
            }
        }

        let row = &norm[start..idx];
        let is_last_row = idx >= norm.len();

        // Lay out the strip along the shorter side of `rem`.
        if rem.width() >= rem.height() {
            // Vertical strip on the left side of `rem`.
            let strip_w = if is_last_row {
                rem.width()
            } else {
                let raw_px = (((rem.width() as u128) * (row_sum as u128) + (rem_total as u128) / 2)
                    / (rem_total as u128)) as i32;
                raw_px.clamp(1, rem.width())
            };
            let strip_rect = Rect::new(rem.left, rem.top, rem.left + strip_w, rem.bottom);
            layout_strip_vertical(row, row_sum, strip_rect, &mut result);
            rem.left = (rem.left + strip_w).min(rem.right);
        } else {
            // Horizontal strip along the top edge of `rem`.
            let strip_h = if is_last_row {
                rem.height()
            } else {
                let raw_px = (((rem.height() as u128) * (row_sum as u128) + (rem_total as u128) / 2)
                    / (rem_total as u128)) as i32;
                raw_px.clamp(1, rem.height())
            };
            let strip_rect = Rect::new(rem.left, rem.top, rem.right, rem.top + strip_h);
            layout_strip_horizontal(row, row_sum, strip_rect, &mut result);
            rem.top = (rem.top + strip_h).min(rem.bottom);
        }

        rem_total = rem_total.saturating_sub(row_sum);
    }

    result
}

/// Exact integer worst aspect ratio (scaled by 1000, where 1000 = 1.0 perfect square)
/// for a candidate strip in Bruls-Huizing-van Wijk squarification.
#[inline]
pub fn worst_aspect_x1000(
    row_sum: u64,
    row_max: u64,
    row_min: u64,
    rem_total: u64,
    short_side: u64,
    long_side: u64,
) -> u64 {
    if row_sum == 0 || row_min == 0 || rem_total == 0 || short_side == 0 || long_side == 0 {
        return u64::MAX;
    }
    // Strip thickness along long_side: L = long_side * row_sum / rem_total
    // Item breadth along short_side:  B_i = short_side * v_i / row_sum
    // Ratio L / B_i = (long_side * row_sum^2) / (rem_total * short_side * v_i)
    let num = (long_side as u128) * (row_sum as u128) * (row_sum as u128);
    let den_base = (rem_total as u128) * (short_side as u128);
    let den_min = den_base * (row_min as u128);
    let den_max = den_base * (row_max as u128);
    if num == 0 || den_min == 0 {
        return u64::MAX;
    }
    let r1 = (num * 1000) / den_min;
    let r2 = (den_max * 1000) / num;
    let worst = if r1 > r2 { r1 } else { r2 };
    if worst > u64::MAX as u128 {
        u64::MAX
    } else {
        worst as u64
    }
}

fn layout_strip_vertical(
    row: &[(usize, u64)],
    row_sum: u64,
    strip: Rect,
    out: &mut Vec<(usize, Rect)>,
) {
    let total_h = strip.height();
    if total_h <= 0 || strip.width() <= 0 || row_sum == 0 {
        return;
    }
    let mut y = strip.top;
    let mut acc_w: u128 = 0;
    let count = row.len();
    for (i, &(id, weight)) in row.iter().enumerate() {
        acc_w += weight as u128;
        let next_y = if i + 1 == count {
            strip.bottom
        } else {
            let offset =
                ((acc_w * (total_h as u128) + (row_sum as u128) / 2) / (row_sum as u128)) as i32;
            (strip.top + offset).clamp(y, strip.bottom)
        };
        if next_y > y {
            out.push((id, Rect::new(strip.left, y, strip.right, next_y)));
        }
        y = next_y;
    }
}

fn layout_strip_horizontal(
    row: &[(usize, u64)],
    row_sum: u64,
    strip: Rect,
    out: &mut Vec<(usize, Rect)>,
) {
    let total_w = strip.width();
    if total_w <= 0 || strip.height() <= 0 || row_sum == 0 {
        return;
    }
    let mut x = strip.left;
    let mut acc_w: u128 = 0;
    let count = row.len();
    for (i, &(id, weight)) in row.iter().enumerate() {
        acc_w += weight as u128;
        let next_x = if i + 1 == count {
            strip.right
        } else {
            let offset =
                ((acc_w * (total_w as u128) + (row_sum as u128) / 2) / (row_sum as u128)) as i32;
            (strip.left + offset).clamp(x, strip.right)
        };
        if next_x > x {
            out.push((id, Rect::new(x, strip.top, next_x, strip.bottom)));
        }
        x = next_x;
    }
}

// ============================================================================
// Pure-Integer 3D Cushion Shading (Van Wijk & Van de Wetering ridge model)
// ============================================================================

/// Fast pure-integer square root (`floor(sqrt(n))`), zero float.
#[inline]
pub const fn isqrt_u32(n: u32) -> u32 {
    if n == 0 {
        return 0;
    }
    let mut x = 1u32 << ((32 - n.leading_zeros() + 1) / 2);
    loop {
        let nx = (x + n / x) >> 1;
        if nx >= x {
            return x;
        }
        x = nx;
    }
}

/// Precomputed reciprocal-length lookup table for fast division-free cushion lighting.
/// Maps `idx = ((r2 - 36864) >> 9).min(255)` -> `65536 / sqrt(r2)`.
const CUSHION_NZ: i32 = 192;
const R2_MIN: u32 = (CUSHION_NZ as u32) * (CUSHION_NZ as u32); // 36_864

const INV_LEN_LUT: [u16; 256] = {
    let mut lut = [0u16; 256];
    let mut i = 0usize;
    while i < 256 {
        let r2 = R2_MIN + ((i as u32) << 9) + 256;
        let len = isqrt_u32(r2);
        lut[i] = if len == 0 { 341 } else { (65536 / len) as u16 };
        i += 1;
    }
    lut
};

/// Compute the 3D cushion shading factor (scaled: 256 = neutral, >256 = specular sheen,
/// <256 = shadowed bevel) for normalized tile coordinate `(u_tile, v_tile)` and parent
/// directory ridge coordinate `(u_dir, v_dir)`, each in `-128..=128`.
#[inline]
pub fn cushion_shade_factor(u_tile: i32, v_tile: i32, u_dir: i32, v_dir: i32) -> i32 {
    // Combine local tile pillow normal + subtle parent folder pillow normal.
    let nx = (u_tile * 155 + u_dir * 65) >> 7; // approx -220..=220
    let ny = (v_tile * 155 + v_dir * 65) >> 7; // approx -220..=220
    let r2 = (nx * nx + ny * ny + CUSHION_NZ * CUSHION_NZ) as u32;
    let lut_idx = ((r2.saturating_sub(R2_MIN)) >> 9).min(255) as usize;
    let inv_len = INV_LEN_LUT[lut_idx] as i32; // 65536 / |N|

    // Directional key light from top-left (-115, -125, +215) plus gentle ambient lift.
    let dot_raw = -nx * 115 - ny * 125 + CUSHION_NZ * 215;
    let diffuse = (dot_raw * inv_len) >> 16; // roughly -30..+265

    // Subtle dome falloff near tile corners for crisp pillow separation.
    let edge_pen = ((u_tile * u_tile + v_tile * v_tile) * 32) >> 15; // 0..32

    // Ambient base (80) + directional diffuse, clamped to [52..340].
    (84 + diffuse - edge_pen).clamp(52, 340)
}

/// Apply a cushion shading factor (`52..=340`) to a base RGB color, adding a crisp
/// specular highlight toward white when `factor > 256`.
#[inline]
pub fn apply_cushion_shade(base: Color, factor: i32, dimmed: bool) -> Color {
    let f = if dimmed { (factor * 105) >> 8 } else { factor };
    if f <= 256 {
        let r = ((base.r as i32 * f) >> 8).clamp(0, 255) as u8;
        let g = ((base.g as i32 * f) >> 8).clamp(0, 255) as u8;
        let b = ((base.b as i32 * f) >> 8).clamp(0, 255) as u8;
        Color::rgb(r, g, b)
    } else {
        let spec = (f - 256).min(115);
        let r = (base.r as i32 + (((255 - base.r as i32) * spec) >> 8)).clamp(0, 255) as u8;
        let g = (base.g as i32 + (((255 - base.g as i32) * spec) >> 8)).clamp(0, 255) as u8;
        let b = (base.b as i32 + (((255 - base.b as i32) * spec) >> 8)).clamp(0, 255) as u8;
        Color::rgb(r, g, b)
    }
}

/// Normalize pixel coordinate `p` inside `[start, start + len)` to `-128..=128`.
#[inline]
pub fn norm_coord_128(p: i32, start: i32, len: i32) -> i32 {
    if len <= 1 {
        return 0;
    }
    let rel = p - start;
    (((2 * rel + 1 - len) * 128) / len).clamp(-128, 128)
}

/// Compute average aspect ratio (x1000) across all tiles in a layout (useful for unit tests).
#[cfg(test)]
pub fn mean_aspect_x1000(tiles: &[TreemapTile]) -> u64 {
    if tiles.is_empty() {
        return 1000;
    }
    let mut sum = 0u64;
    for t in tiles {
        let w = t.rect.width().max(1) as u64;
        let h = t.rect.height().max(1) as u64;
        let aspect = if w >= h { (w * 1000) / h } else { (h * 1000) / w };
        sum = sum.saturating_add(aspect);
    }
    sum / (tiles.len() as u64)
}
