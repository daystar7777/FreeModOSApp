//! CircuitSim — Deterministic pure-integer `880 x 580` at `(68, 46)` PCB/schematic layout,
//! pointer hit-testing (`UiTarget`), and orthogonal Manhattan wire routing.
//! Every interactive widget rectangle is strictly inside `880 x 580` and pairwise non-overlapping.

use alloc::vec::Vec;
use gui_core::Rect;

use crate::model::{Component, Wire, CANVAS_H, CANVAS_W};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const APP_CONTROL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H);
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const PARTS_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 108, CANVAS_H);
pub const CANVAS_RECT: Rect = Rect::from_xywh(108, 68, CANVAS_W, CANVAS_H);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(652, 68, WIN_W - 652, 486);
pub const SCOPE_RECT: Rect = Rect::from_xywh(0, 424, 652, 130);
pub const SCOPE_WAVE_RECT: Rect = Rect::from_xywh(6, 450, 640, 98);
pub const TELEMETRY_RECT: Rect = Rect::from_xywh(658, 252, 216, 88);
pub const TRUTH_TABLE_RECT: Rect = Rect::from_xywh(658, 346, 216, 144);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar (18)
    Preset(usize),
    RunPause,
    StepClock,
    ResetPreset,
    WireMode,
    RotateComp,
    DeleteComp,
    Undo,
    Redo,
    ExportCir,
    ExportSvg,
    ExportPng,
    ExportPdf,
    SaveProj,
    LoadProj,

    // Left Parts & Quick Inputs Rail (18)
    Part(usize),
    SelectMode,
    PlaceMode,
    AddPartQuick,
    ToggleGrid,
    ToggleProbes,
    QuickInput(usize),

    // Bottom Scope Strip Header (3)
    ScopeTick,
    ScopeClear,
    ScopeCycle,

    // Right Inspector (17)
    PrevComp,
    NextComp,
    ToggleCompState,
    ParamDec,
    ParamNominal,
    ParamInc,
    NudgeLeft,
    NudgeRight,
    NudgeUp,
    NudgeDown,
    WireNext,
    PrevWire,
    NextWire,
    DeleteWire,
    PathInput,
    NewBlank,
    ExportAll,

    // Center Schematic Canvas (1)
    Canvas,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, `x = 6..874`, strictly non-overlapping)
// ============================================================================

pub fn preset_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(6, 37, 50, 26),
        1 => Rect::from_xywh(59, 37, 46, 26),
        2 => Rect::from_xywh(108, 37, 54, 26),
        _ => Rect::from_xywh(165, 37, 44, 26),
    }
}

pub fn run_pause_rect() -> Rect { Rect::from_xywh(221, 37, 58, 26) }
pub fn step_clock_rect() -> Rect { Rect::from_xywh(282, 37, 46, 26) }
pub fn reset_preset_rect() -> Rect { Rect::from_xywh(331, 37, 50, 26) }

pub fn wire_mode_rect() -> Rect { Rect::from_xywh(393, 37, 46, 26) }
pub fn rotate_comp_rect() -> Rect { Rect::from_xywh(442, 37, 38, 26) }
pub fn delete_comp_rect() -> Rect { Rect::from_xywh(483, 37, 38, 26) }
pub fn undo_rect() -> Rect { Rect::from_xywh(524, 37, 44, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(571, 37, 44, 26) }

pub fn export_cir_rect() -> Rect { Rect::from_xywh(627, 37, 38, 26) }
pub fn export_svg_rect() -> Rect { Rect::from_xywh(668, 37, 38, 26) }
pub fn export_png_rect() -> Rect { Rect::from_xywh(709, 37, 38, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(750, 37, 38, 26) }
pub fn save_proj_rect() -> Rect { Rect::from_xywh(791, 37, 40, 26) }
pub fn load_proj_rect() -> Rect { Rect::from_xywh(834, 37, 40, 26) }

// ============================================================================
// Left Component Palette & Quick Inputs Rail (`x = 0..108`, `y = 68..424`)
// ============================================================================

pub fn part_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(6 + col * 50, 90 + row * 28, 46, 24)
}

pub fn select_mode_rect() -> Rect { Rect::from_xywh(6, 242, 46, 24) }
pub fn place_mode_rect() -> Rect { Rect::from_xywh(56, 242, 46, 24) }
pub fn add_part_quick_rect() -> Rect { Rect::from_xywh(6, 270, 96, 24) }
pub fn toggle_grid_rect() -> Rect { Rect::from_xywh(6, 298, 46, 24) }
pub fn toggle_probes_rect() -> Rect { Rect::from_xywh(56, 298, 46, 24) }

pub fn quick_input_rect(idx: usize) -> Rect {
    Rect::from_xywh(6, 346 + (idx as i32) * 25, 96, 22)
}

// ============================================================================
// Bottom Logic Analyzer / Scope Header Controls (`y = 426..446`, `h = 20`)
// ============================================================================

pub fn scope_tick_rect() -> Rect { Rect::from_xywh(492, 426, 52, 20) }
pub fn scope_clear_rect() -> Rect { Rect::from_xywh(548, 426, 48, 20) }
pub fn scope_cycle_rect() -> Rect { Rect::from_xywh(600, 426, 46, 20) }

// ============================================================================
// Right Inspector (`x = 658..874`, `y = 68..554`, strictly non-overlapping)
// ============================================================================

pub fn prev_comp_rect() -> Rect { Rect::from_xywh(658, 88, 52, 22) }
pub fn next_comp_rect() -> Rect { Rect::from_xywh(714, 88, 52, 22) }
pub fn toggle_comp_state_rect() -> Rect { Rect::from_xywh(770, 88, 104, 22) }

pub fn comp_summary_rect() -> Rect { Rect::from_xywh(658, 114, 216, 52) }

pub fn param_dec_rect() -> Rect { Rect::from_xywh(658, 170, 50, 22) }
pub fn param_nominal_rect() -> Rect { Rect::from_xywh(712, 170, 108, 22) }
pub fn param_inc_rect() -> Rect { Rect::from_xywh(824, 170, 50, 22) }

pub fn nudge_left_rect() -> Rect { Rect::from_xywh(658, 196, 28, 22) }
pub fn nudge_right_rect() -> Rect { Rect::from_xywh(690, 196, 28, 22) }
pub fn nudge_up_rect() -> Rect { Rect::from_xywh(722, 196, 28, 22) }
pub fn nudge_down_rect() -> Rect { Rect::from_xywh(754, 196, 28, 22) }
pub fn wire_next_rect() -> Rect { Rect::from_xywh(786, 196, 88, 22) }

pub fn prev_wire_rect() -> Rect { Rect::from_xywh(658, 222, 60, 22) }
pub fn next_wire_rect() -> Rect { Rect::from_xywh(722, 222, 60, 22) }
pub fn del_wire_rect() -> Rect { Rect::from_xywh(786, 222, 88, 22) }

pub fn path_input_rect() -> Rect { Rect::from_xywh(658, 508, 216, 22) }
pub fn new_blank_rect() -> Rect { Rect::from_xywh(658, 532, 104, 20) }
pub fn export_all_rect() -> Rect { Rect::from_xywh(766, 532, 108, 20) }

// ============================================================================
// Coordinate Mapping & Pointer Hit-Testing
// ============================================================================

#[inline]
pub fn window_to_canvas(wx: i32, wy: i32) -> (i32, i32) {
    (wx - CANVAS_RECT.left, wy - CANVAS_RECT.top)
}

pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    // Top Toolbar
    for i in 0..4 {
        if preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::Preset(i));
        }
    }
    if run_pause_rect().contains_point(x, y) { return Some(UiTarget::RunPause); }
    if step_clock_rect().contains_point(x, y) { return Some(UiTarget::StepClock); }
    if reset_preset_rect().contains_point(x, y) { return Some(UiTarget::ResetPreset); }
    if wire_mode_rect().contains_point(x, y) { return Some(UiTarget::WireMode); }
    if rotate_comp_rect().contains_point(x, y) { return Some(UiTarget::RotateComp); }
    if delete_comp_rect().contains_point(x, y) { return Some(UiTarget::DeleteComp); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if export_cir_rect().contains_point(x, y) { return Some(UiTarget::ExportCir); }
    if export_svg_rect().contains_point(x, y) { return Some(UiTarget::ExportSvg); }
    if export_png_rect().contains_point(x, y) { return Some(UiTarget::ExportPng); }
    if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
    if save_proj_rect().contains_point(x, y) { return Some(UiTarget::SaveProj); }
    if load_proj_rect().contains_point(x, y) { return Some(UiTarget::LoadProj); }

    // Left Rail
    for i in 0..10 {
        if part_rect(i).contains_point(x, y) {
            return Some(UiTarget::Part(i));
        }
    }
    if select_mode_rect().contains_point(x, y) { return Some(UiTarget::SelectMode); }
    if place_mode_rect().contains_point(x, y) { return Some(UiTarget::PlaceMode); }
    if add_part_quick_rect().contains_point(x, y) { return Some(UiTarget::AddPartQuick); }
    if toggle_grid_rect().contains_point(x, y) { return Some(UiTarget::ToggleGrid); }
    if toggle_probes_rect().contains_point(x, y) { return Some(UiTarget::ToggleProbes); }
    for i in 0..3 {
        if quick_input_rect(i).contains_point(x, y) {
            return Some(UiTarget::QuickInput(i));
        }
    }

    // Scope Header
    if scope_tick_rect().contains_point(x, y) { return Some(UiTarget::ScopeTick); }
    if scope_clear_rect().contains_point(x, y) { return Some(UiTarget::ScopeClear); }
    if scope_cycle_rect().contains_point(x, y) { return Some(UiTarget::ScopeCycle); }

    // Right Inspector
    if prev_comp_rect().contains_point(x, y) { return Some(UiTarget::PrevComp); }
    if next_comp_rect().contains_point(x, y) { return Some(UiTarget::NextComp); }
    if toggle_comp_state_rect().contains_point(x, y) { return Some(UiTarget::ToggleCompState); }
    if param_dec_rect().contains_point(x, y) { return Some(UiTarget::ParamDec); }
    if param_nominal_rect().contains_point(x, y) { return Some(UiTarget::ParamNominal); }
    if param_inc_rect().contains_point(x, y) { return Some(UiTarget::ParamInc); }
    if nudge_left_rect().contains_point(x, y) { return Some(UiTarget::NudgeLeft); }
    if nudge_right_rect().contains_point(x, y) { return Some(UiTarget::NudgeRight); }
    if nudge_up_rect().contains_point(x, y) { return Some(UiTarget::NudgeUp); }
    if nudge_down_rect().contains_point(x, y) { return Some(UiTarget::NudgeDown); }
    if wire_next_rect().contains_point(x, y) { return Some(UiTarget::WireNext); }
    if prev_wire_rect().contains_point(x, y) { return Some(UiTarget::PrevWire); }
    if next_wire_rect().contains_point(x, y) { return Some(UiTarget::NextWire); }
    if del_wire_rect().contains_point(x, y) { return Some(UiTarget::DeleteWire); }
    if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }
    if new_blank_rect().contains_point(x, y) { return Some(UiTarget::NewBlank); }
    if export_all_rect().contains_point(x, y) { return Some(UiTarget::ExportAll); }

    // Center Schematic Canvas
    if CANVAS_RECT.contains_point(x, y) {
        return Some(UiTarget::Canvas);
    }
    None
}

// ============================================================================
// Orthogonal Manhattan Wire Routing (Pure Integer)
// ============================================================================

/// Compute clean orthogonal polyline waypoints `(x, y)` in canvas-local coordinates.
pub fn route_wire_points(wire: &Wire, comps: &[Component]) -> Vec<(i32, i32)> {
    let mut pts = Vec::with_capacity(6);
    let Some(fc) = comps.iter().find(|c| c.id == wire.from_comp) else {
        return pts;
    };
    let Some(tc) = comps.iter().find(|c| c.id == wire.to_comp) else {
        return pts;
    };
    let Some((x0, y0)) = fc.pin_pos(wire.from_pin) else {
        return pts;
    };
    let Some((x1, y1)) = tc.pin_pos(wire.to_pin) else {
        return pts;
    };

    pts.push((x0, y0));

    if let Some(by) = wire.bus_y {
        // Feedback / bus detour routing (e.g. SR NAND Latch cross-coupled paths)
        let exit_x = wire.elbow_x.unwrap_or(x0 + 18);
        let entry_x = x1 - 18;
        pts.push((exit_x, y0));
        pts.push((exit_x, by));
        pts.push((entry_x, by));
        pts.push((entry_x, y1));
        pts.push((x1, y1));
        return pts;
    }

    if y0 == y1 && x1 >= x0 {
        pts.push((x1, y1));
        return pts;
    }

    if tc.rot == 1 && wire.to_pin == 0 && x1 >= x0 && y1 > y0 {
        // Horizontal drop into vertical top pin (e.g., R1.out -> vertical R2.in)
        pts.push((x1, y0));
        pts.push((x1, y1));
        return pts;
    }

    if x1 >= x0 + 8 {
        let mid_x = wire.elbow_x.unwrap_or((x0 + x1) / 2);
        pts.push((mid_x, y0));
        pts.push((mid_x, y1));
        pts.push((x1, y1));
    } else {
        // Backward loop without explicit bus_y: route neatly around midpoint
        let exit_x = x0 + 18;
        let entry_x = x1 - 18;
        let mid_y = if y0 <= y1 {
            (y0 + y1) / 2
        } else {
            (y0 + y1) / 2
        };
        pts.push((exit_x, y0));
        pts.push((exit_x, mid_y));
        pts.push((entry_x, mid_y));
        pts.push((entry_x, y1));
        pts.push((x1, y1));
    }
    pts
}

/// Find the topmost component whose body contains canvas point `(cx, cy)`.
pub fn hit_component(comps: &[Component], cx: i32, cy: i32) -> Option<u32> {
    for c in comps.iter().rev() {
        let (bx, by, bw, bh) = c.body_bounds();
        let pad = 6;
        if cx >= bx - pad && cx <= bx + bw + pad && cy >= by - pad && cy <= by + bh + pad {
            return Some(c.id);
        }
    }
    None
}

/// Find the closest pin within radius `11px` of canvas point `(cx, cy)`.
pub fn hit_pin(comps: &[Component], cx: i32, cy: i32) -> Option<(u32, usize, bool)> {
    let mut best: Option<(i32, u32, usize, bool)> = None;
    for c in comps {
        for p in 0..c.kind.pin_count() {
            if let (Some((px, py)), Some((is_out, _, _))) = (c.pin_pos(p), c.kind.local_pin(p)) {
                let d2 = (cx - px) * (cx - px) + (cy - py) * (cy - py);
                if d2 <= 121 {
                    match best {
                        Some((bd, _, _, _)) if d2 >= bd => {}
                        _ => best = Some((d2, c.id, p, is_out)),
                    }
                }
            }
        }
    }
    best.map(|(_, cid, pid, is_out)| (cid, pid, is_out))
}
