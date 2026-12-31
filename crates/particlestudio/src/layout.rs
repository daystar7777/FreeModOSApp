//! ParticleStudio — Deterministic pure-integer `880 x 580` at `(68, 46)` studio layout
//! shared by both `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::model::{
    BlendMode, ColorThemeId, EmitterShape, ParamId, ParticleShape, PresetId, FRAME_COUNT,
    STAGE_SIM_SIZE,
};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;

/// Titlebar command-controller region for `NID_APP_CTL` (`id=1`), strictly disjoint from toolbar.
pub fn app_control_rect() -> Rect { Rect::from_xywh(8, 4, 780, 24) }

/// Non-overlapping right-side timeline header strip used as `Role::ScrollArea` parent for 24 frames.
pub fn timeline_scroll_rect() -> Rect { Rect::from_xywh(480, 459, 390, 26) }

pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const LEFT_PANEL_RECT: Rect = Rect::from_xywh(0, 68, 204, 384);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(204, 68, 388, 384);
pub const RIGHT_PANEL_RECT: Rect = Rect::from_xywh(592, 68, WIN_W - 592, 384);
pub const TIMELINE_RECT: Rect = Rect::from_xywh(0, 452, WIN_W, 102);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const STAGE_DRAW_W: u32 = 320;
pub const STAGE_DRAW_H: u32 = 320;
pub const STAGE_RECT: Rect = Rect::from_xywh(238, 98, STAGE_DRAW_W as i32, STAGE_DRAW_H as i32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    SaveConfig,
    LoadConfig,
    ExportGif,
    ExportSheet,
    ExportPng,
    Undo,
    Redo,

    // Left Panel
    Preset(usize),
    EmitterShape(usize),
    ParticleShape(usize),
    BlendMode(usize),
    ColorTheme(usize),

    // Right Panel
    ParamDec(usize),
    ParamBar(usize),
    ParamInc(usize),
    PathInput,

    // Bottom Timeline
    PrevFrame,
    PlayPause,
    NextFrame,
    Fps12,
    Fps24,
    LoopToggle,
    Reseed,
    FrameDot(usize),

    // Center Stage
    Stage,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn save_btn_rect() -> Rect { Rect::from_xywh(8, 37, 50, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(62, 37, 50, 26) }
pub fn export_gif_rect() -> Rect { Rect::from_xywh(124, 37, 52, 26) }
pub fn export_sheet_rect() -> Rect { Rect::from_xywh(180, 37, 62, 26) }
pub fn export_png_rect() -> Rect { Rect::from_xywh(246, 37, 52, 26) }
pub fn undo_rect() -> Rect { Rect::from_xywh(310, 37, 52, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(366, 37, 52, 26) }
pub fn toolbar_badge_rect() -> Rect { Rect::from_xywh(430, 37, 442, 26) }

// ============================================================================
// Left Panel (`x = 0..204`, `y = 68..452`)
// ============================================================================

pub fn preset_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(8 + col * 96, 88 + row * 28, 92, 24)
}

pub fn emitter_shape_rect(idx: usize) -> Rect {
    Rect::from_xywh(8 + (idx as i32) * 64, 194, 60, 23)
}

pub fn particle_shape_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(8 + col * 96, 238 + row * 27, 92, 23)
}

pub fn blend_mode_rect(idx: usize) -> Rect {
    Rect::from_xywh(8 + (idx as i32) * 96, 309, 92, 23)
}

pub fn color_ramp_bar_rect() -> Rect {
    Rect::from_xywh(8, 357, 188, 18)
}

pub fn color_theme_rect(idx: usize) -> Rect {
    let col = (idx % 3) as i32;
    let row = (idx / 3) as i32;
    Rect::from_xywh(8 + col * 64, 381 + row * 26, 60, 22)
}

// ============================================================================
// Right Panel — Emitter Parameters Inspector (`x = 592..880`, `y = 68..452`)
// ============================================================================

pub fn param_row_top(idx: usize) -> i32 {
    90 + (idx as i32) * 33
}

pub fn param_dec_rect(idx: usize) -> Rect {
    Rect::from_xywh(602, param_row_top(idx) + 13, 26, 18)
}

pub fn param_bar_rect(idx: usize) -> Rect {
    Rect::from_xywh(632, param_row_top(idx) + 15, 208, 14)
}

pub fn param_inc_rect(idx: usize) -> Rect {
    Rect::from_xywh(844, param_row_top(idx) + 13, 26, 18)
}

pub fn path_input_rect() -> Rect {
    Rect::from_xywh(602, 408, 268, 24)
}

// ============================================================================
// Bottom Timeline & 24-Frame Scrubber (`x = 0..880`, `y = 452..554`)
// ============================================================================

pub fn prev_frame_rect() -> Rect { Rect::from_xywh(10, 459, 46, 26) }
pub fn play_pause_rect() -> Rect { Rect::from_xywh(60, 459, 86, 26) }
pub fn next_frame_rect() -> Rect { Rect::from_xywh(150, 459, 46, 26) }
pub fn fps12_rect() -> Rect { Rect::from_xywh(208, 459, 58, 26) }
pub fn fps24_rect() -> Rect { Rect::from_xywh(270, 459, 58, 26) }
pub fn loop_rect() -> Rect { Rect::from_xywh(340, 459, 58, 26) }
pub fn reseed_rect() -> Rect { Rect::from_xywh(402, 459, 68, 26) }

pub fn scrubber_card_rect() -> Rect { Rect::from_xywh(10, 493, 860, 53) }

pub fn frame_dot_rect(frame: usize) -> Rect {
    Rect::from_xywh(20 + (frame as i32) * 35, 498, 32, 43)
}

// ============================================================================
// Pure-Integer Stage & Parameter Slider Coordinate Mapping
// ============================================================================

/// Map window pixel `(sx, sy)` inside `STAGE_RECT` to logical stage coords `(0..=255, 0..=255)`.
pub fn stage_to_sim(sx: i32, sy: i32) -> Option<(i32, i32)> {
    if !STAGE_RECT.contains_point(sx, sy) {
        return None;
    }
    let rx = sx - STAGE_RECT.left;
    let ry = sy - STAGE_RECT.top;
    let w = (STAGE_RECT.width() - 1).max(1);
    let h = (STAGE_RECT.height() - 1).max(1);
    let ox = ((rx * (STAGE_SIM_SIZE - 1)) / w).clamp(0, STAGE_SIM_SIZE - 1);
    let oy = ((ry * (STAGE_SIM_SIZE - 1)) / h).clamp(0, STAGE_SIM_SIZE - 1);
    Some((ox, oy))
}

/// Map logical emitter origin `(ox, oy)` (`0..=255`) to screen pixel coordinates inside `STAGE_RECT`.
pub fn sim_to_stage(ox: i32, oy: i32) -> (i32, i32) {
    let sx = STAGE_RECT.left
        + ((ox.clamp(0, STAGE_SIM_SIZE - 1) * (STAGE_RECT.width() - 1)) / (STAGE_SIM_SIZE - 1));
    let sy = STAGE_RECT.top
        + ((oy.clamp(0, STAGE_SIM_SIZE - 1) * (STAGE_RECT.height() - 1)) / (STAGE_SIM_SIZE - 1));
    (sx, sy)
}

/// Map a pointer X coordinate on `param_bar_rect(idx)` to a clamped integer parameter value.
pub fn bar_x_to_param_value(param: ParamId, sx: i32) -> i32 {
    let r = param_bar_rect(param as usize);
    let (mn, mx, _) = param.bounds_step();
    let rel = (sx - r.left).clamp(0, r.width());
    let span = mx - mn;
    (mn + (rel * span + r.width() / 2) / r.width().max(1)).clamp(mn, mx)
}

/// Deterministic hit-test across all interactive UI regions.
pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    let toolbar: &[(Rect, UiTarget)] = &[
        (save_btn_rect(), UiTarget::SaveConfig),
        (load_btn_rect(), UiTarget::LoadConfig),
        (export_gif_rect(), UiTarget::ExportGif),
        (export_sheet_rect(), UiTarget::ExportSheet),
        (export_png_rect(), UiTarget::ExportPng),
        (undo_rect(), UiTarget::Undo),
        (redo_rect(), UiTarget::Redo),
    ];
    for &(r, tgt) in toolbar {
        if r.contains_point(x, y) {
            return Some(tgt);
        }
    }

    for i in 0..PresetId::ALL.len() {
        if preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::Preset(i));
        }
    }
    for i in 0..EmitterShape::ALL.len() {
        if emitter_shape_rect(i).contains_point(x, y) {
            return Some(UiTarget::EmitterShape(i));
        }
    }
    for i in 0..ParticleShape::ALL.len() {
        if particle_shape_rect(i).contains_point(x, y) {
            return Some(UiTarget::ParticleShape(i));
        }
    }
    for i in 0..BlendMode::ALL.len() {
        if blend_mode_rect(i).contains_point(x, y) {
            return Some(UiTarget::BlendMode(i));
        }
    }
    for i in 0..ColorThemeId::ALL.len() {
        if color_theme_rect(i).contains_point(x, y) {
            return Some(UiTarget::ColorTheme(i));
        }
    }

    for i in 0..ParamId::ALL.len() {
        if param_dec_rect(i).contains_point(x, y) {
            return Some(UiTarget::ParamDec(i));
        }
        if param_bar_rect(i).contains_point(x, y) {
            return Some(UiTarget::ParamBar(i));
        }
        if param_inc_rect(i).contains_point(x, y) {
            return Some(UiTarget::ParamInc(i));
        }
    }
    if path_input_rect().contains_point(x, y) {
        return Some(UiTarget::PathInput);
    }

    let transport: &[(Rect, UiTarget)] = &[
        (prev_frame_rect(), UiTarget::PrevFrame),
        (play_pause_rect(), UiTarget::PlayPause),
        (next_frame_rect(), UiTarget::NextFrame),
        (fps12_rect(), UiTarget::Fps12),
        (fps24_rect(), UiTarget::Fps24),
        (loop_rect(), UiTarget::LoopToggle),
        (reseed_rect(), UiTarget::Reseed),
    ];
    for &(r, tgt) in transport {
        if r.contains_point(x, y) {
            return Some(tgt);
        }
    }

    for f in 0..FRAME_COUNT {
        if frame_dot_rect(f).contains_point(x, y) {
            return Some(UiTarget::FrameDot(f));
        }
    }

    if STAGE_RECT.contains_point(x, y) {
        return Some(UiTarget::Stage);
    }
    None
}
