//! AniStudio Pro — Deterministic pure-integer `900 x 600` studio layout shared by
//! both `ui.rs` (rendering + pointer hit-testing) and `semantic.rs` (OS-Native Semantic UI).

use gui_core::Rect;

use crate::engine::{Tool, MAX_TIMELINE_COLS};
use crate::model::{LAYER_COUNT, STAGE_H, STAGE_W, SWATCH_COUNT};
use crate::raster::StageXform;

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const TITLEBAR_H: i32 = 32;
/// Reserved root `NID_APP_CTL` (`id=1`) semantic command controller rect in the titlebar band
/// (strictly in-bounds, disjoint from close/minimize buttons and `TOOLBAR_RECT`).
pub const APP_CTL_RECT: Rect = Rect::from_xywh(10, 4, 800, 24);
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const TOOL_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 94, 338);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(94, 68, 594, 338);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(688, 68, WIN_W - 688, 338);
pub const TIMELINE_RECT: Rect = Rect::from_xywh(0, 406, WIN_W, 168);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    NewProj,
    SaveProj,
    LoadProj,
    ExportGif,
    ExportSvg,
    ExportSheet,
    Undo,
    Redo,
    DelShape,
    OnionToggle,
    AutoTween,
    Fps6,
    Fps12,
    Fps24,
    LoopToggle,
    PlayPause,

    Tool(usize),
    FillToggle,
    Swatch(usize),
    StrokeDown,
    StrokeUp,
    StarMode,
    AddShape,

    DupShape,
    FrontShape,
    BackShape,
    ResetDemo,
    ClearCell,
    PathInput,

    FirstFrame,
    PrevFrame,
    NextFrame,
    LastFrame,
    AddBlankFrame,
    DupFrame,
    DelFrame,
    TimelinePrevPage,
    TimelineNextPage,
    LayerVis(usize),
    LayerSelect(usize),
    FrameCell(usize, usize), // (layer_idx, visible_col)

    Stage,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly within `0..900`)
// ============================================================================

pub fn new_btn_rect() -> Rect { Rect::from_xywh(6, 37, 36, 26) }
pub fn save_btn_rect() -> Rect { Rect::from_xywh(45, 37, 46, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(94, 37, 46, 26) }
pub fn export_gif_rect() -> Rect { Rect::from_xywh(146, 37, 48, 26) }
pub fn export_svg_rect() -> Rect { Rect::from_xywh(197, 37, 48, 26) }
pub fn export_sheet_rect() -> Rect { Rect::from_xywh(248, 37, 50, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(307, 37, 44, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(354, 37, 44, 26) }
pub fn del_shape_rect() -> Rect { Rect::from_xywh(401, 37, 44, 26) }

pub fn onion_rect() -> Rect { Rect::from_xywh(454, 37, 68, 26) }
pub fn tween_rect() -> Rect { Rect::from_xywh(525, 37, 74, 26) }

pub fn fps6_rect() -> Rect { Rect::from_xywh(608, 37, 40, 26) }
pub fn fps12_rect() -> Rect { Rect::from_xywh(651, 37, 44, 26) }
pub fn fps24_rect() -> Rect { Rect::from_xywh(698, 37, 44, 26) }

pub fn loop_rect() -> Rect { Rect::from_xywh(751, 37, 46, 26) }
pub fn play_rect() -> Rect { Rect::from_xywh(800, 37, 94, 26) }

// ============================================================================
// Left Tool Rail (`x = 0..94`, `y = 68..406`)
// ============================================================================

pub fn tool_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(6 + col * 43, 74 + row * 30, 39, 26)
}

pub fn fill_toggle_rect() -> Rect {
    tool_rect(7)
}

pub fn swatch_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(6 + col * 43, 212 + row * 22, 39, 18)
}

pub fn stroke_width_slider_rect() -> Rect { Rect::from_xywh(6, 300, 82, 18) }
pub fn stroke_down_rect() -> Rect { Rect::from_xywh(6, 320, 39, 24) }
pub fn stroke_up_rect() -> Rect { Rect::from_xywh(49, 320, 39, 24) }
pub fn star_mode_rect() -> Rect { Rect::from_xywh(6, 350, 82, 24) }
pub fn add_shape_rect() -> Rect { Rect::from_xywh(6, 378, 82, 22) }

// ============================================================================
// Right Inspector (`x = 688..900`, `y = 68..406`)
// ============================================================================

pub fn frame_info_rect() -> Rect { Rect::from_xywh(694, 74, 200, 48) }
pub fn sel_info_rect() -> Rect { Rect::from_xywh(694, 128, 200, 52) }
pub fn dup_shape_rect() -> Rect { Rect::from_xywh(694, 186, 64, 24) }
pub fn front_shape_rect() -> Rect { Rect::from_xywh(762, 186, 64, 24) }
pub fn back_shape_rect() -> Rect { Rect::from_xywh(830, 186, 64, 24) }
pub fn reset_demo_rect() -> Rect { Rect::from_xywh(694, 218, 98, 24) }
pub fn clear_cell_rect() -> Rect { Rect::from_xywh(796, 218, 98, 24) }
pub fn path_input_rect() -> Rect { Rect::from_xywh(694, 272, 200, 26) }
pub fn export_card_rect() -> Rect { Rect::from_xywh(694, 306, 200, 92) }

// ============================================================================
// Bottom Multi-Layer Timeline (`x = 0..900`, `y = 406..574`)
// ============================================================================

pub fn first_frame_rect() -> Rect { Rect::from_xywh(82, 411, 28, 24) }
pub fn prev_frame_rect() -> Rect { Rect::from_xywh(113, 411, 28, 24) }
pub fn next_frame_rect() -> Rect { Rect::from_xywh(144, 411, 28, 24) }
pub fn last_frame_rect() -> Rect { Rect::from_xywh(175, 411, 28, 24) }
pub fn add_blank_frame_rect() -> Rect { Rect::from_xywh(212, 411, 72, 24) }
pub fn dup_frame_rect() -> Rect { Rect::from_xywh(288, 411, 68, 24) }
pub fn del_frame_rect() -> Rect { Rect::from_xywh(360, 411, 68, 24) }
pub fn timeline_prev_page_rect() -> Rect { Rect::from_xywh(780, 411, 54, 24) }
pub fn timeline_next_page_rect() -> Rect { Rect::from_xywh(838, 411, 54, 24) }

pub fn layers_list_rect() -> Rect { Rect::from_xywh(6, 440, 132, 18) }
pub fn timeline_frames_rect() -> Rect { Rect::from_xywh(144, 440, 748, 18) }

pub fn layer_row_top(layer: usize) -> i32 {
    462 + (layer as i32) * 36
}

pub fn layer_vis_rect(layer: usize) -> Rect {
    Rect::from_xywh(8, layer_row_top(layer) + 4, 24, 24)
}

pub fn layer_select_rect(layer: usize) -> Rect {
    Rect::from_xywh(36, layer_row_top(layer) + 4, 102, 24)
}

pub fn frame_cell_rect(layer: usize, col: usize) -> Rect {
    Rect::from_xywh(144 + (col as i32) * 46, layer_row_top(layer) + 2, 44, 28)
}

pub fn frame_ruler_rect(col: usize) -> Rect {
    Rect::from_xywh(144 + (col as i32) * 46, 440, 44, 18)
}

/// Compute exact pixel-perfect centered stage rect & transform inside `VIEWPORT_RECT`.
pub fn stage_viewport(stage_w: i32, stage_h: i32) -> (Rect, StageXform) {
    let aw = stage_w.max(64) as f32;
    let ah = stage_h.max(64) as f32;
    let scale = if stage_w == STAGE_W && stage_h == STAGE_H {
        1.0
    } else {
        let max_w = (VIEWPORT_RECT.width() as f32) - 24.0;
        let max_h = (VIEWPORT_RECT.height() as f32) - 24.0;
        (max_w / aw).min(max_h / ah).clamp(0.25, 2.0)
    };
    let sw = libm::roundf(aw * scale) as i32;
    let sh = libm::roundf(ah * scale) as i32;
    let left = VIEWPORT_RECT.left + (VIEWPORT_RECT.width() - sw) / 2;
    let top = VIEWPORT_RECT.top + (VIEWPORT_RECT.height() - sh) / 2;
    (
        Rect::from_xywh(left, top, sw, sh),
        StageXform { ox: left as f32, oy: top as f32, scale },
    )
}

/// Hit-test a window-local pointer coordinate against all interactive controls.
pub fn hit_ui(x: i32, y: i32, visible_cols: usize) -> Option<UiTarget> {
    if new_btn_rect().contains_point(x, y) { return Some(UiTarget::NewProj); }
    if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveProj); }
    if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadProj); }
    if export_gif_rect().contains_point(x, y) { return Some(UiTarget::ExportGif); }
    if export_svg_rect().contains_point(x, y) { return Some(UiTarget::ExportSvg); }
    if export_sheet_rect().contains_point(x, y) { return Some(UiTarget::ExportSheet); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if del_shape_rect().contains_point(x, y) { return Some(UiTarget::DelShape); }
    if onion_rect().contains_point(x, y) { return Some(UiTarget::OnionToggle); }
    if tween_rect().contains_point(x, y) { return Some(UiTarget::AutoTween); }
    if fps6_rect().contains_point(x, y) { return Some(UiTarget::Fps6); }
    if fps12_rect().contains_point(x, y) { return Some(UiTarget::Fps12); }
    if fps24_rect().contains_point(x, y) { return Some(UiTarget::Fps24); }
    if loop_rect().contains_point(x, y) { return Some(UiTarget::LoopToggle); }
    if play_rect().contains_point(x, y) { return Some(UiTarget::PlayPause); }

    for i in 0..Tool::ALL.len() {
        if tool_rect(i).contains_point(x, y) {
            return Some(UiTarget::Tool(i));
        }
    }
    if fill_toggle_rect().contains_point(x, y) { return Some(UiTarget::FillToggle); }
    for i in 0..SWATCH_COUNT {
        if swatch_rect(i).contains_point(x, y) {
            return Some(UiTarget::Swatch(i));
        }
    }
    if stroke_down_rect().contains_point(x, y) { return Some(UiTarget::StrokeDown); }
    if stroke_up_rect().contains_point(x, y) { return Some(UiTarget::StrokeUp); }
    if star_mode_rect().contains_point(x, y) { return Some(UiTarget::StarMode); }
    if add_shape_rect().contains_point(x, y) { return Some(UiTarget::AddShape); }

    if dup_shape_rect().contains_point(x, y) { return Some(UiTarget::DupShape); }
    if front_shape_rect().contains_point(x, y) { return Some(UiTarget::FrontShape); }
    if back_shape_rect().contains_point(x, y) { return Some(UiTarget::BackShape); }
    if reset_demo_rect().contains_point(x, y) { return Some(UiTarget::ResetDemo); }
    if clear_cell_rect().contains_point(x, y) { return Some(UiTarget::ClearCell); }
    if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }

    if first_frame_rect().contains_point(x, y) { return Some(UiTarget::FirstFrame); }
    if prev_frame_rect().contains_point(x, y) { return Some(UiTarget::PrevFrame); }
    if next_frame_rect().contains_point(x, y) { return Some(UiTarget::NextFrame); }
    if last_frame_rect().contains_point(x, y) { return Some(UiTarget::LastFrame); }
    if add_blank_frame_rect().contains_point(x, y) { return Some(UiTarget::AddBlankFrame); }
    if dup_frame_rect().contains_point(x, y) { return Some(UiTarget::DupFrame); }
    if del_frame_rect().contains_point(x, y) { return Some(UiTarget::DelFrame); }
    if timeline_prev_page_rect().contains_point(x, y) { return Some(UiTarget::TimelinePrevPage); }
    if timeline_next_page_rect().contains_point(x, y) { return Some(UiTarget::TimelineNextPage); }

    let cols = visible_cols.min(MAX_TIMELINE_COLS);
    for layer in 0..LAYER_COUNT {
        if layer_vis_rect(layer).contains_point(x, y) {
            return Some(UiTarget::LayerVis(layer));
        }
        if layer_select_rect(layer).contains_point(x, y) {
            return Some(UiTarget::LayerSelect(layer));
        }
        for col in 0..cols {
            if frame_cell_rect(layer, col).contains_point(x, y) {
                return Some(UiTarget::FrameCell(layer, col));
            }
        }
    }
    // Clicking the frame ruler also jumps to that frame on active layer
    for col in 0..cols {
        if frame_ruler_rect(col).contains_point(x, y) {
            return Some(UiTarget::FrameCell(usize::MAX, col));
        }
    }

    if VIEWPORT_RECT.contains_point(x, y) {
        return Some(UiTarget::Stage);
    }
    None
}
