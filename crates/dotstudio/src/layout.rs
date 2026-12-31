//! DotStudio Pro — Deterministic pure-integer `900 x 600` at `(60, 44)` studio layout
//! shared by both `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::model::{CANVAS_PRESETS, LAYER_COUNT, PALETTE_SLOTS, Tool};

pub const WIN_X: i32 = 60;
pub const WIN_Y: i32 = 44;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const TOOL_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 108, 356);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(108, 68, 572, 356);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(680, 68, WIN_W - 680, 356);
pub const TIMELINE_RECT: Rect = Rect::from_xywh(0, 424, WIN_W, 150);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    NewProj,
    SaveProj,
    LoadProj,
    ExportGif,
    ExportSheet,
    ExportAtlas,
    ExportGpl,
    Undo,
    Redo,
    SymX,
    SymY,
    TilePreview,
    OnionToggle,
    GridToggle,
    ZoomOut,
    ZoomIn,
    Fps8,
    Fps12,
    PlayPause,

    // Left Rail
    Tool(usize),
    PixelPerfectToggle,
    FillShapesToggle,
    ToolModeCycle,
    SwapFgBg,
    Swatch(usize),
    ImportPalette,
    ExportHex,
    ExportPal,

    // Right Inspector
    SizePreset(usize),
    FlipH,
    FlipV,
    ClearLayer,
    ReloadDemo,
    LoopToggle,
    PathInput,

    // Bottom Timeline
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
    LayerLock(usize),
    LayerSelect(usize),
    FrameCell(usize, usize),

    // Center Canvas
    Canvas,
}

// ============================================================================
// Root App Control, Inspector Sliders, and Timeline Containers
// ============================================================================

pub fn app_control_rect() -> Rect { Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H) }
pub fn zoom_slider_rect() -> Rect { Rect::from_xywh(770, 80, 118, 20) }
pub fn fps_slider_rect() -> Rect { Rect::from_xywh(770, 102, 118, 20) }
pub fn layers_list_rect() -> Rect { Rect::from_xywh(6, 474, 158, 98) }
pub fn timeline_area_rect() -> Rect { Rect::from_xywh(164, 454, 728, 118) }

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..900`)
// ============================================================================

pub fn new_btn_rect() -> Rect { Rect::from_xywh(6, 37, 36, 26) }
pub fn save_btn_rect() -> Rect { Rect::from_xywh(45, 37, 42, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(90, 37, 42, 26) }
pub fn export_gif_rect() -> Rect { Rect::from_xywh(139, 37, 40, 26) }
pub fn export_sheet_rect() -> Rect { Rect::from_xywh(182, 37, 48, 26) }
pub fn export_atlas_rect() -> Rect { Rect::from_xywh(233, 37, 46, 26) }
pub fn export_gpl_rect() -> Rect { Rect::from_xywh(282, 37, 38, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(330, 37, 44, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(377, 37, 44, 26) }

pub fn sym_x_rect() -> Rect { Rect::from_xywh(431, 37, 46, 26) }
pub fn sym_y_rect() -> Rect { Rect::from_xywh(480, 37, 46, 26) }
pub fn tile_rect() -> Rect { Rect::from_xywh(529, 37, 40, 26) }
pub fn onion_rect() -> Rect { Rect::from_xywh(572, 37, 52, 26) }
pub fn grid_rect() -> Rect { Rect::from_xywh(627, 37, 42, 26) }

pub fn zoom_out_rect() -> Rect { Rect::from_xywh(679, 37, 26, 26) }
pub fn zoom_in_rect() -> Rect { Rect::from_xywh(708, 37, 26, 26) }
pub fn fps8_rect() -> Rect { Rect::from_xywh(741, 37, 30, 26) }
pub fn fps12_rect() -> Rect { Rect::from_xywh(774, 37, 34, 26) }
pub fn play_rect() -> Rect { Rect::from_xywh(814, 37, 80, 26) }

// ============================================================================
// Left Tool & Palette Rail (`x = 0..108`, `y = 68..424`)
// ============================================================================

pub fn tool_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(6 + col * 50, 72 + row * 24, 46, 22)
}

pub fn opts_divider_y() -> i32 { 199 }

pub fn pixel_perfect_rect() -> Rect { Rect::from_xywh(6, 209, 46, 22) }
pub fn fill_shapes_rect() -> Rect { Rect::from_xywh(56, 209, 46, 22) }
pub fn tool_mode_rect() -> Rect { Rect::from_xywh(6, 234, 96, 22) }

pub fn fg_preview_rect() -> Rect { Rect::from_xywh(6, 264, 22, 21) }
pub fn bg_preview_rect() -> Rect { Rect::from_xywh(30, 264, 22, 21) }
pub fn swap_fg_bg_rect() -> Rect { Rect::from_xywh(56, 264, 46, 21) }

pub fn swatch_rect(idx: usize) -> Rect {
    let col = (idx % 4) as i32;
    let row = (idx / 4) as i32;
    Rect::from_xywh(6 + col * 24, 289 + row * 20, 22, 18)
}

pub fn import_pal_rect() -> Rect { Rect::from_xywh(6, 372, 46, 22) }
pub fn export_hex_rect() -> Rect { Rect::from_xywh(56, 372, 46, 22) }
pub fn export_pal_rect() -> Rect { Rect::from_xywh(6, 398, 96, 22) }

// ============================================================================
// Right Inspector (`x = 680..900`, `y = 68..424`)
// ============================================================================

pub fn preview_card_rect() -> Rect { Rect::from_xywh(688, 74, 204, 92) }
pub fn preview_box_rect() -> Rect { Rect::from_xywh(694, 86, 68, 68) }

pub fn size_preset_rect(idx: usize) -> Rect {
    Rect::from_xywh(688 + (idx as i32) * 52, 174, 48, 24)
}

pub fn flip_h_rect() -> Rect { Rect::from_xywh(688, 204, 65, 24) }
pub fn flip_v_rect() -> Rect { Rect::from_xywh(757, 204, 65, 24) }
pub fn clear_layer_rect() -> Rect { Rect::from_xywh(826, 204, 66, 24) }

pub fn reload_demo_rect() -> Rect { Rect::from_xywh(688, 234, 100, 24) }
pub fn loop_rect() -> Rect { Rect::from_xywh(792, 234, 100, 24) }

pub fn path_input_rect() -> Rect { Rect::from_xywh(688, 282, 204, 26) }
pub fn export_card_rect() -> Rect { Rect::from_xywh(688, 316, 204, 100) }

// ============================================================================
// Bottom Multi-Layer Timeline (`x = 0..900`, `y = 424..574`)
// ============================================================================

pub fn first_frame_rect() -> Rect { Rect::from_xywh(76, 429, 28, 24) }
pub fn prev_frame_rect() -> Rect { Rect::from_xywh(107, 429, 28, 24) }
pub fn next_frame_rect() -> Rect { Rect::from_xywh(138, 429, 28, 24) }
pub fn last_frame_rect() -> Rect { Rect::from_xywh(169, 429, 28, 24) }
pub fn add_blank_frame_rect() -> Rect { Rect::from_xywh(205, 429, 64, 24) }
pub fn dup_frame_rect() -> Rect { Rect::from_xywh(273, 429, 48, 24) }
pub fn del_frame_rect() -> Rect { Rect::from_xywh(325, 429, 54, 24) }
pub fn timeline_prev_page_rect() -> Rect { Rect::from_xywh(780, 429, 54, 24) }
pub fn timeline_next_page_rect() -> Rect { Rect::from_xywh(838, 429, 54, 24) }

pub fn layer_row_top(layer: usize) -> i32 {
    476 + (layer as i32) * 32
}

pub fn layer_vis_rect(layer: usize) -> Rect {
    Rect::from_xywh(8, layer_row_top(layer) + 2, 24, 24)
}

pub fn layer_lock_rect(layer: usize) -> Rect {
    Rect::from_xywh(35, layer_row_top(layer) + 2, 22, 24)
}

pub fn layer_select_rect(layer: usize) -> Rect {
    Rect::from_xywh(60, layer_row_top(layer) + 2, 100, 24)
}

pub fn frame_ruler_rect(col: usize) -> Rect {
    Rect::from_xywh(166 + (col as i32) * 60, 456, 56, 17)
}

pub fn frame_cell_rect(layer: usize, col: usize) -> Rect {
    Rect::from_xywh(166 + (col as i32) * 60, layer_row_top(layer) + 2, 56, 24)
}

// ============================================================================
// Pure-Integer Canvas Viewport Coordinate Mapping (Normal & 3×3 Tilemap)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasGeom {
    pub draw_rect: Rect,
    pub cell_px: i32,
    pub tile_mode: bool,
    pub tile_w_px: i32,
    pub tile_h_px: i32,
}

/// Compute the centered integer canvas rectangle inside `VIEWPORT_RECT`.
pub fn canvas_geometry(w: u32, h: u32, zoom: i32, tile_preview: bool) -> CanvasGeom {
    let wi = w.max(1) as i32;
    let hi = h.max(1) as i32;
    let avail_w = VIEWPORT_RECT.width() - 16;
    let avail_h = VIEWPORT_RECT.height() - 16;

    if tile_preview {
        // Fit a 3×3 seamless mosaic inside the viewport
        let max_cell_w = (avail_w / (wi * 3)).max(1);
        let max_cell_h = (avail_h / (hi * 3)).max(1);
        let cell = zoom.min(max_cell_w).min(max_cell_h).max(1);
        let tw = wi * cell;
        let th = hi * cell;
        let total_w = tw * 3;
        let total_h = th * 3;
        let left = VIEWPORT_RECT.left + (VIEWPORT_RECT.width() - total_w) / 2;
        let top = VIEWPORT_RECT.top + (VIEWPORT_RECT.height() - total_h) / 2;
        CanvasGeom {
            draw_rect: Rect::from_xywh(left, top, total_w, total_h),
            cell_px: cell,
            tile_mode: true,
            tile_w_px: tw,
            tile_h_px: th,
        }
    } else {
        let max_cell_w = (avail_w / wi).max(1);
        let max_cell_h = (avail_h / hi).max(1);
        let cell = zoom.min(max_cell_w).min(max_cell_h).max(1);
        let total_w = wi * cell;
        let total_h = hi * cell;
        let left = VIEWPORT_RECT.left + (VIEWPORT_RECT.width() - total_w) / 2;
        let top = VIEWPORT_RECT.top + (VIEWPORT_RECT.height() - total_h) / 2;
        CanvasGeom {
            draw_rect: Rect::from_xywh(left, top, total_w, total_h),
            cell_px: cell,
            tile_mode: false,
            tile_w_px: total_w,
            tile_h_px: total_h,
        }
    }
}

/// Map window pixel `(sx, sy)` to integer sprite pixel `(px, py)`.
pub fn screen_to_canvas(
    sx: i32,
    sy: i32,
    w: u32,
    h: u32,
    zoom: i32,
    tile_preview: bool,
) -> Option<(i32, i32)> {
    let g = canvas_geometry(w, h, zoom, tile_preview);
    if !g.draw_rect.contains_point(sx, sy) {
        return None;
    }
    let rx = (sx - g.draw_rect.left) / g.cell_px;
    let ry = (sy - g.draw_rect.top) / g.cell_px;
    let wi = w as i32;
    let hi = h as i32;
    if g.tile_mode {
        Some((rx.rem_euclid(wi), ry.rem_euclid(hi)))
    } else if rx >= 0 && ry >= 0 && rx < wi && ry < hi {
        Some((rx, ry))
    } else {
        None
    }
}

/// Hit-test all interactive UI targets deterministically.
pub fn hit_ui(x: i32, y: i32, vis_cols: usize, swatch_count: usize) -> Option<UiTarget> {
    let toolbar: &[(Rect, UiTarget)] = &[
        (new_btn_rect(), UiTarget::NewProj),
        (save_btn_rect(), UiTarget::SaveProj),
        (load_btn_rect(), UiTarget::LoadProj),
        (export_gif_rect(), UiTarget::ExportGif),
        (export_sheet_rect(), UiTarget::ExportSheet),
        (export_atlas_rect(), UiTarget::ExportAtlas),
        (export_gpl_rect(), UiTarget::ExportGpl),
        (undo_rect(), UiTarget::Undo),
        (redo_rect(), UiTarget::Redo),
        (sym_x_rect(), UiTarget::SymX),
        (sym_y_rect(), UiTarget::SymY),
        (tile_rect(), UiTarget::TilePreview),
        (onion_rect(), UiTarget::OnionToggle),
        (grid_rect(), UiTarget::GridToggle),
        (zoom_out_rect(), UiTarget::ZoomOut),
        (zoom_in_rect(), UiTarget::ZoomIn),
        (fps8_rect(), UiTarget::Fps8),
        (fps12_rect(), UiTarget::Fps12),
        (play_rect(), UiTarget::PlayPause),
    ];
    for &(r, tgt) in toolbar {
        if r.contains_point(x, y) {
            return Some(tgt);
        }
    }

    for i in 0..Tool::ALL.len() {
        if tool_rect(i).contains_point(x, y) {
            return Some(UiTarget::Tool(i));
        }
    }
    if pixel_perfect_rect().contains_point(x, y) {
        return Some(UiTarget::PixelPerfectToggle);
    }
    if fill_shapes_rect().contains_point(x, y) {
        return Some(UiTarget::FillShapesToggle);
    }
    if tool_mode_rect().contains_point(x, y) {
        return Some(UiTarget::ToolModeCycle);
    }
    if swap_fg_bg_rect().contains_point(x, y) {
        return Some(UiTarget::SwapFgBg);
    }
    for i in 0..swatch_count.min(PALETTE_SLOTS) {
        if swatch_rect(i).contains_point(x, y) {
            return Some(UiTarget::Swatch(i));
        }
    }
    if import_pal_rect().contains_point(x, y) {
        return Some(UiTarget::ImportPalette);
    }
    if export_hex_rect().contains_point(x, y) {
        return Some(UiTarget::ExportHex);
    }
    if export_pal_rect().contains_point(x, y) {
        return Some(UiTarget::ExportPal);
    }

    for i in 0..CANVAS_PRESETS.len() {
        if size_preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::SizePreset(i));
        }
    }
    if flip_h_rect().contains_point(x, y) {
        return Some(UiTarget::FlipH);
    }
    if flip_v_rect().contains_point(x, y) {
        return Some(UiTarget::FlipV);
    }
    if clear_layer_rect().contains_point(x, y) {
        return Some(UiTarget::ClearLayer);
    }
    if reload_demo_rect().contains_point(x, y) {
        return Some(UiTarget::ReloadDemo);
    }
    if loop_rect().contains_point(x, y) {
        return Some(UiTarget::LoopToggle);
    }
    if path_input_rect().contains_point(x, y) {
        return Some(UiTarget::PathInput);
    }

    let tl_btns: &[(Rect, UiTarget)] = &[
        (first_frame_rect(), UiTarget::FirstFrame),
        (prev_frame_rect(), UiTarget::PrevFrame),
        (next_frame_rect(), UiTarget::NextFrame),
        (last_frame_rect(), UiTarget::LastFrame),
        (add_blank_frame_rect(), UiTarget::AddBlankFrame),
        (dup_frame_rect(), UiTarget::DupFrame),
        (del_frame_rect(), UiTarget::DelFrame),
        (timeline_prev_page_rect(), UiTarget::TimelinePrevPage),
        (timeline_next_page_rect(), UiTarget::TimelineNextPage),
    ];
    for &(r, tgt) in tl_btns {
        if r.contains_point(x, y) {
            return Some(tgt);
        }
    }

    for li in 0..LAYER_COUNT {
        if layer_vis_rect(li).contains_point(x, y) {
            return Some(UiTarget::LayerVis(li));
        }
        if layer_lock_rect(li).contains_point(x, y) {
            return Some(UiTarget::LayerLock(li));
        }
        if layer_select_rect(li).contains_point(x, y) {
            return Some(UiTarget::LayerSelect(li));
        }
        for col in 0..vis_cols {
            if frame_cell_rect(li, col).contains_point(x, y) {
                return Some(UiTarget::FrameCell(li, col));
            }
        }
    }

    if VIEWPORT_RECT.contains_point(x, y) {
        return Some(UiTarget::Canvas);
    }
    None
}
