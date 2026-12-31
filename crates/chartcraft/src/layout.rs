//! ChartCraft — Deterministic pure-integer `880 x 580` at `(68, 46)` UI layout,
//! pointer hit-testing (`UiTarget`), and topological LR/TD graph auto-layout.
//! Every interactive widget rectangle is strictly in-bounds and pairwise non-overlapping.

use alloc::{collections::VecDeque, vec, vec::Vec};
use gui_core::Rect;

use crate::model::{
    snap_coord, DiagramEdge, DiagramMode, DiagramNode, LayoutDir, NodeShape, ACCENT_PALETTE,
    CANVAS_WORLD_H, CANVAS_WORLD_W, GRID_STEP,
};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const APP_CTL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H);
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const CANVAS_RECT: Rect = Rect::from_xywh(0, 68, CANVAS_WORLD_W, CANVAS_WORLD_H);
pub const MERMAID_PANEL_RECT: Rect = Rect::from_xywh(0, 412, CANVAS_WORLD_W, 142);
pub const MERMAID_HEADER_RECT: Rect = Rect::from_xywh(0, 412, CANVAS_WORLD_W, 28);
pub const MERMAID_EDITOR_RECT: Rect = Rect::from_xywh(8, 444, CANVAS_WORLD_W - 16, 104);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(CANVAS_WORLD_W, 68, WIN_W - CANVAS_WORLD_W, 486);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar (18)
    Preset(usize),
    LayoutLr,
    LayoutTd,
    ToggleOrtho,
    ToggleSnap,
    AddNode,
    ConnectMode,
    Undo,
    Redo,
    ExportSvg,
    ExportPng,
    ExportPdf,
    ExportMmd,
    SaveProj,
    LoadProj,

    // Bottom Mermaid Panel (5)
    ApplyMmd,
    SyncMmd,
    DemoMmd,
    ReloadPreset,
    MermaidEditor,

    // Right Inspector (32)
    PrevNode,
    NextNode,
    DeleteNode,
    NodeLabelInput,
    Shape(usize),
    Color(usize),
    NudgeLeft,
    NudgeRight,
    NudgeUp,
    NudgeDown,
    DuplicateNode,
    PrevEdge,
    NextEdge,
    DeleteEdge,
    EdgeLabelInput,
    CycleTarget,
    ConnectTarget,
    ReverseEdge,
    ToggleDashed,
    ToggleGrid,
    PathInput,
    LoadMmd,
    NewDiagram,

    // Visual Canvas (1)
    Canvas,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`, non-overlapping)
// ============================================================================

pub fn preset_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(6, 37, 48, 26),
        1 => Rect::from_xywh(57, 37, 42, 26),
        2 => Rect::from_xywh(102, 37, 44, 26),
        _ => Rect::from_xywh(149, 37, 48, 26),
    }
}

pub fn layout_lr_rect() -> Rect { Rect::from_xywh(208, 37, 32, 26) }
pub fn layout_td_rect() -> Rect { Rect::from_xywh(243, 37, 32, 26) }
pub fn ortho_rect() -> Rect { Rect::from_xywh(278, 37, 54, 26) }
pub fn snap_rect() -> Rect { Rect::from_xywh(335, 37, 48, 26) }

pub fn add_node_rect() -> Rect { Rect::from_xywh(394, 37, 54, 26) }
pub fn connect_mode_rect() -> Rect { Rect::from_xywh(451, 37, 44, 26) }
pub fn undo_rect() -> Rect { Rect::from_xywh(498, 37, 46, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(547, 37, 46, 26) }

pub fn export_svg_rect() -> Rect { Rect::from_xywh(604, 37, 42, 26) }
pub fn export_png_rect() -> Rect { Rect::from_xywh(649, 37, 42, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(694, 37, 42, 26) }
pub fn export_mmd_rect() -> Rect { Rect::from_xywh(739, 37, 46, 26) }
pub fn save_proj_rect() -> Rect { Rect::from_xywh(788, 37, 42, 26) }
pub fn load_proj_rect() -> Rect { Rect::from_xywh(833, 37, 41, 26) }

// ============================================================================
// Bottom Mermaid Panel Header (`y = 415..437`, `h = 22`)
// ============================================================================

pub fn apply_mmd_rect() -> Rect { Rect::from_xywh(330, 415, 82, 22) }
pub fn sync_mmd_rect() -> Rect { Rect::from_xywh(416, 415, 74, 22) }
pub fn demo_mmd_rect() -> Rect { Rect::from_xywh(494, 415, 72, 22) }
pub fn reload_preset_rect() -> Rect { Rect::from_xywh(570, 415, 62, 22) }
pub fn mermaid_scroll_hdr_rect() -> Rect { Rect::from_xywh(8, 415, 316, 22) }

// ============================================================================
// Right Inspector (`x = 648..872`, width `224`, `y = 68..554`, non-overlapping)
// ============================================================================

pub fn node_inspector_hdr_rect() -> Rect { Rect::from_xywh(648, 72, 224, 18) }
pub fn edge_inspector_hdr_rect() -> Rect { Rect::from_xywh(648, 289, 224, 18) }

pub fn prev_node_rect() -> Rect { Rect::from_xywh(648, 94, 54, 22) }
pub fn next_node_rect() -> Rect { Rect::from_xywh(706, 94, 54, 22) }
pub fn del_node_rect() -> Rect { Rect::from_xywh(764, 94, 108, 22) }

pub fn node_label_rect() -> Rect { Rect::from_xywh(648, 138, 224, 24) }

pub fn shape_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(648, 184, 42, 22),
        1 => Rect::from_xywh(693, 184, 42, 22),
        2 => Rect::from_xywh(738, 184, 42, 22),
        3 => Rect::from_xywh(783, 184, 42, 22),
        _ => Rect::from_xywh(828, 184, 44, 22),
    }
}

pub fn color_rect(idx: usize) -> Rect {
    let i = idx.min(ACCENT_PALETTE.len() - 1) as i32;
    Rect::from_xywh(648 + i * 38, 228, 34, 22)
}

pub fn nudge_left_rect() -> Rect { Rect::from_xywh(648, 256, 28, 22) }
pub fn nudge_right_rect() -> Rect { Rect::from_xywh(679, 256, 28, 22) }
pub fn nudge_up_rect() -> Rect { Rect::from_xywh(710, 256, 28, 22) }
pub fn nudge_down_rect() -> Rect { Rect::from_xywh(741, 256, 28, 22) }
pub fn dup_node_rect() -> Rect { Rect::from_xywh(774, 256, 98, 22) }

pub fn prev_edge_rect() -> Rect { Rect::from_xywh(648, 310, 54, 22) }
pub fn next_edge_rect() -> Rect { Rect::from_xywh(706, 310, 54, 22) }
pub fn del_edge_rect() -> Rect { Rect::from_xywh(764, 310, 108, 22) }

pub fn edge_label_rect() -> Rect { Rect::from_xywh(648, 354, 224, 24) }

pub fn cycle_target_rect() -> Rect { Rect::from_xywh(648, 384, 110, 22) }
pub fn connect_target_rect() -> Rect { Rect::from_xywh(762, 384, 110, 22) }

pub fn reverse_edge_rect() -> Rect { Rect::from_xywh(648, 412, 72, 22) }
pub fn dashed_edge_rect() -> Rect { Rect::from_xywh(724, 412, 72, 22) }
pub fn grid_toggle_rect() -> Rect { Rect::from_xywh(800, 412, 72, 22) }

pub fn path_input_rect() -> Rect { Rect::from_xywh(648, 464, 224, 24) }

pub fn load_mmd_rect() -> Rect { Rect::from_xywh(648, 494, 110, 22) }
pub fn new_diagram_rect() -> Rect { Rect::from_xywh(762, 494, 110, 22) }

pub fn summary_badge_rect() -> Rect { Rect::from_xywh(648, 522, 224, 24) }

/// Hit-test a window-local coordinate `(x, y)` against every interactive control.
pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    if TOOLBAR_RECT.contains_point(x, y) {
        for i in 0..DiagramMode::ALL.len() {
            if preset_rect(i).contains_point(x, y) {
                return Some(UiTarget::Preset(i));
            }
        }
        if layout_lr_rect().contains_point(x, y) { return Some(UiTarget::LayoutLr); }
        if layout_td_rect().contains_point(x, y) { return Some(UiTarget::LayoutTd); }
        if ortho_rect().contains_point(x, y) { return Some(UiTarget::ToggleOrtho); }
        if snap_rect().contains_point(x, y) { return Some(UiTarget::ToggleSnap); }
        if add_node_rect().contains_point(x, y) { return Some(UiTarget::AddNode); }
        if connect_mode_rect().contains_point(x, y) { return Some(UiTarget::ConnectMode); }
        if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
        if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
        if export_svg_rect().contains_point(x, y) { return Some(UiTarget::ExportSvg); }
        if export_png_rect().contains_point(x, y) { return Some(UiTarget::ExportPng); }
        if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
        if export_mmd_rect().contains_point(x, y) { return Some(UiTarget::ExportMmd); }
        if save_proj_rect().contains_point(x, y) { return Some(UiTarget::SaveProj); }
        if load_proj_rect().contains_point(x, y) { return Some(UiTarget::LoadProj); }
        return None;
    }

    if CANVAS_RECT.contains_point(x, y) {
        return Some(UiTarget::Canvas);
    }

    if MERMAID_PANEL_RECT.contains_point(x, y) {
        if apply_mmd_rect().contains_point(x, y) { return Some(UiTarget::ApplyMmd); }
        if sync_mmd_rect().contains_point(x, y) { return Some(UiTarget::SyncMmd); }
        if demo_mmd_rect().contains_point(x, y) { return Some(UiTarget::DemoMmd); }
        if reload_preset_rect().contains_point(x, y) { return Some(UiTarget::ReloadPreset); }
        if MERMAID_EDITOR_RECT.contains_point(x, y) { return Some(UiTarget::MermaidEditor); }
        return None;
    }

    if INSPECTOR_RECT.contains_point(x, y) {
        if prev_node_rect().contains_point(x, y) { return Some(UiTarget::PrevNode); }
        if next_node_rect().contains_point(x, y) { return Some(UiTarget::NextNode); }
        if del_node_rect().contains_point(x, y) { return Some(UiTarget::DeleteNode); }
        if node_label_rect().contains_point(x, y) { return Some(UiTarget::NodeLabelInput); }
        for i in 0..NodeShape::ALL.len() {
            if shape_rect(i).contains_point(x, y) {
                return Some(UiTarget::Shape(i));
            }
        }
        for i in 0..ACCENT_PALETTE.len() {
            if color_rect(i).contains_point(x, y) {
                return Some(UiTarget::Color(i));
            }
        }
        if nudge_left_rect().contains_point(x, y) { return Some(UiTarget::NudgeLeft); }
        if nudge_right_rect().contains_point(x, y) { return Some(UiTarget::NudgeRight); }
        if nudge_up_rect().contains_point(x, y) { return Some(UiTarget::NudgeUp); }
        if nudge_down_rect().contains_point(x, y) { return Some(UiTarget::NudgeDown); }
        if dup_node_rect().contains_point(x, y) { return Some(UiTarget::DuplicateNode); }

        if prev_edge_rect().contains_point(x, y) { return Some(UiTarget::PrevEdge); }
        if next_edge_rect().contains_point(x, y) { return Some(UiTarget::NextEdge); }
        if del_edge_rect().contains_point(x, y) { return Some(UiTarget::DeleteEdge); }
        if edge_label_rect().contains_point(x, y) { return Some(UiTarget::EdgeLabelInput); }
        if cycle_target_rect().contains_point(x, y) { return Some(UiTarget::CycleTarget); }
        if connect_target_rect().contains_point(x, y) { return Some(UiTarget::ConnectTarget); }
        if reverse_edge_rect().contains_point(x, y) { return Some(UiTarget::ReverseEdge); }
        if dashed_edge_rect().contains_point(x, y) { return Some(UiTarget::ToggleDashed); }
        if grid_toggle_rect().contains_point(x, y) { return Some(UiTarget::ToggleGrid); }

        if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }
        if load_mmd_rect().contains_point(x, y) { return Some(UiTarget::LoadMmd); }
        if new_diagram_rect().contains_point(x, y) { return Some(UiTarget::NewDiagram); }
    }

    None
}

/// Convert window-local pointer coordinate `(x, y)` to canvas-local coordinate `(cx, cy)`.
#[inline]
pub fn window_to_canvas(x: i32, y: i32) -> (i32, i32) {
    (x - CANVAS_RECT.left, y - CANVAS_RECT.top)
}

/// Pure-integer layered topological Auto-Layout (`LR` Left-to-Right or `TD` Top-Down).
/// Guarantees every node stays strictly inside the `640 x 344` canvas viewport cleanly spaced.
pub fn auto_layout_graph(
    nodes: &mut [DiagramNode],
    edges: &[DiagramEdge],
    dir: LayoutDir,
    snap_to_grid: bool,
) {
    let n = nodes.len();
    if n == 0 {
        return;
    }

    // Build adjacency list & in-degrees over indices 0..n
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg: Vec<usize> = vec![0; n];

    for e in edges {
        let Some(u) = nodes.iter().position(|nd| nd.id == e.from) else {
            continue;
        };
        let Some(v) = nodes.iter().position(|nd| nd.id == e.to) else {
            continue;
        };
        if u == v || adj[u].contains(&v) {
            continue;
        }
        adj[u].push(v);
        indeg[v] += 1;
    }

    // Topological Kahn layering with deterministic cycle-breaking fallback
    let mut layer: Vec<usize> = vec![0; n];
    let mut visited: Vec<bool> = vec![false; n];
    let mut queue: VecDeque<usize> = VecDeque::new();

    for i in 0..n {
        if indeg[i] == 0 {
            queue.push_back(i);
            visited[i] = true;
        }
    }

    let mut remaining = n;
    while remaining > 0 {
        if queue.is_empty() {
            // Cycle present: pick earliest unvisited node
            if let Some(pick) = (0..n).find(|&i| !visited[i]) {
                visited[pick] = true;
                queue.push_back(pick);
            } else {
                break;
            }
        }
        while let Some(u) = queue.pop_front() {
            remaining = remaining.saturating_sub(1);
            for &v in &adj[u] {
                if !visited[v] {
                    if layer[v] < layer[u] + 1 {
                        layer[v] = layer[u] + 1;
                    }
                    indeg[v] = indeg[v].saturating_sub(1);
                    if indeg[v] == 0 {
                        visited[v] = true;
                        queue.push_back(v);
                    }
                }
            }
        }
    }

    let max_layer = layer.iter().copied().max().unwrap_or(0);
    let num_layers = max_layer + 1;
    let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); num_layers];
    for (idx, &ly) in layer.iter().enumerate() {
        buckets[ly].push(idx);
    }

    let pad_x = 16i32;
    let pad_top = 34i32;
    let pad_bot = 14i32;
    let usable_w = CANVAS_WORLD_W - pad_x * 2;
    let usable_h = CANVAS_WORLD_H - pad_top - pad_bot;

    match dir {
        LayoutDir::Lr => {
            // Fit node widths gracefully if there are many columns
            let max_col_w = ((usable_w - (num_layers as i32 - 1) * 28) / (num_layers as i32)).clamp(76, 134);
            for nd in nodes.iter_mut() {
                nd.w = nd.w.clamp(76, max_col_w);
            }

            let col_widths: Vec<i32> = buckets
                .iter()
                .map(|b| b.iter().map(|&i| nodes[i].w).max().unwrap_or(100))
                .collect();
            let total_w: i32 = col_widths.iter().sum();
            let gap_x = if num_layers > 1 {
                ((usable_w - total_w) / (num_layers as i32 - 1)).clamp(14, 68)
            } else {
                0
            };
            let span_w = total_w + gap_x * (num_layers as i32 - 1);
            let mut cur_x = pad_x + ((usable_w - span_w).max(0)) / 2;

            for (li, bucket) in buckets.iter().enumerate() {
                let cw = col_widths[li];
                let count = bucket.len() as i32;
                let max_h = if count > 0 {
                    ((usable_h - (count - 1) * 14) / count).clamp(34, 58)
                } else {
                    46
                };
                let mut total_h = 0i32;
                for &ni in bucket {
                    nodes[ni].h = nodes[ni].h.min(max_h).max(34);
                    total_h += nodes[ni].h;
                }
                let gap_y = if count > 1 {
                    ((usable_h - total_h) / (count - 1)).clamp(12, 64)
                } else {
                    0
                };
                let span_h = total_h + gap_y * (count - 1).max(0);
                let mut cur_y = pad_top + ((usable_h - span_h).max(0)) / 2;

                for &ni in bucket {
                    let nw = nodes[ni].w;
                    let nh = nodes[ni].h;
                    let mut nx = cur_x + (cw - nw) / 2;
                    let mut ny = cur_y;
                    if snap_to_grid {
                        nx = snap_coord(nx, GRID_STEP);
                        ny = snap_coord(ny, GRID_STEP);
                    }
                    nodes[ni].x = nx.clamp(8, CANVAS_WORLD_W - nw - 8);
                    nodes[ni].y = ny.clamp(30, CANVAS_WORLD_H - nh - 8);
                    cur_y += nh + gap_y;
                }
                cur_x += cw + gap_x;
            }
        }
        LayoutDir::Td => {
            let max_row_h = ((usable_h - (num_layers as i32 - 1) * 20) / (num_layers as i32)).clamp(34, 56);
            for nd in nodes.iter_mut() {
                nd.h = nd.h.clamp(34, max_row_h);
            }
            let row_heights: Vec<i32> = buckets
                .iter()
                .map(|b| b.iter().map(|&i| nodes[i].h).max().unwrap_or(44))
                .collect();
            let total_h: i32 = row_heights.iter().sum();
            let gap_y = if num_layers > 1 {
                ((usable_h - total_h) / (num_layers as i32 - 1)).clamp(16, 56)
            } else {
                0
            };
            let span_h = total_h + gap_y * (num_layers as i32 - 1);
            let mut cur_y = pad_top + ((usable_h - span_h).max(0)) / 2;

            for (li, bucket) in buckets.iter().enumerate() {
                let rh = row_heights[li];
                let count = bucket.len() as i32;
                let max_w = if count > 0 {
                    ((usable_w - (count - 1) * 16) / count).clamp(76, 136)
                } else {
                    112
                };
                let mut total_w = 0i32;
                for &ni in bucket {
                    nodes[ni].w = nodes[ni].w.min(max_w).max(76);
                    total_w += nodes[ni].w;
                }
                let gap_x = if count > 1 {
                    ((usable_w - total_w) / (count - 1)).clamp(14, 60)
                } else {
                    0
                };
                let span_w = total_w + gap_x * (count - 1).max(0);
                let mut cur_x = pad_x + ((usable_w - span_w).max(0)) / 2;

                for &ni in bucket {
                    let nw = nodes[ni].w;
                    let nh = nodes[ni].h;
                    let mut nx = cur_x;
                    let mut ny = cur_y + (rh - nh) / 2;
                    if snap_to_grid {
                        nx = snap_coord(nx, GRID_STEP);
                        ny = snap_coord(ny, GRID_STEP);
                    }
                    nodes[ni].x = nx.clamp(8, CANVAS_WORLD_W - nw - 8);
                    nodes[ni].y = ny.clamp(30, CANVAS_WORLD_H - nh - 8);
                    cur_x += nw + gap_x;
                }
                cur_y += rh + gap_y;
            }
        }
    }
}
