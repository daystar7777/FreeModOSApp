//! RefBoard — Deterministic pure-integer `880 x 580` at `(68, 46)` studio layout,
//! world-to-screen camera transforms, and pointer hit-testing shared by `ui.rs` and `semantic.rs`.

use gui_core::Rect;

use crate::model::{RefCard, CARD_HEADER_H, PALETTE_SLOTS, ZOOM_STEPS};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const CANVAS_RECT: Rect = Rect::from_xywh(0, 68, 668, 432);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(668, 68, WIN_W - 668, 432);
pub const PALETTE_BAR_RECT: Rect = Rect::from_xywh(0, 500, WIN_W, 54);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const MAX_VISIBLE_CARD_LIST: usize = 5;

pub const DEFAULT_CAM_X: i32 = 334;
pub const DEFAULT_CAM_Y: i32 = 216;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    AddImage,
    AddNote,
    AddStudy,
    SaveBoard,
    LoadBoard,
    ExportPng,
    ExportGpl,
    ExportHex,
    Undo,
    Redo,
    ToolSelect,
    ToolEyedropper,
    GlobalGrayscale,
    ArrangeGrid,
    ArrangeRow,
    FocusSelected,
    CenterCanvas,
    ZoomOut,
    ZoomCycle,
    ZoomIn,

    // Right Inspector
    CardScaleDown,
    CardScaleReset,
    CardScaleUp,
    CardFlipH,
    CardFlipV,
    CardGrayscale,
    CardBringFront,
    CardLock,
    CardDelete,
    ZoomPreset(usize),
    NoteInput,
    PinColor,
    ResetShowcase,
    CardListItem(usize),
    PathInput,

    // Bottom Palette Bar
    ExtractPalette,
    SortPalette,
    PaletteSlot(usize),

    // Main Canvas
    Canvas,
}

// ============================================================================
// Root App Command Controller (`NID_APP_CTL = 1`) in titlebar band
// ============================================================================

pub fn app_control_rect() -> Rect { Rect::from_xywh(8, 4, 800, 24) }

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `x = 0..880`)
// ============================================================================

pub fn add_img_rect() -> Rect { Rect::from_xywh(6, 37, 42, 26) }
pub fn add_note_rect() -> Rect { Rect::from_xywh(51, 37, 48, 26) }
pub fn add_study_rect() -> Rect { Rect::from_xywh(102, 37, 52, 26) }

pub fn save_rect() -> Rect { Rect::from_xywh(163, 37, 40, 26) }
pub fn load_rect() -> Rect { Rect::from_xywh(206, 37, 40, 26) }
pub fn export_png_rect() -> Rect { Rect::from_xywh(249, 37, 38, 26) }
pub fn export_gpl_rect() -> Rect { Rect::from_xywh(290, 37, 36, 26) }
pub fn export_hex_rect() -> Rect { Rect::from_xywh(329, 37, 36, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(374, 37, 42, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(419, 37, 42, 26) }

pub fn tool_select_rect() -> Rect { Rect::from_xywh(470, 37, 44, 26) }
pub fn tool_pick_rect() -> Rect { Rect::from_xywh(517, 37, 40, 26) }
pub fn global_gray_rect() -> Rect { Rect::from_xywh(560, 37, 42, 26) }

pub fn arrange_grid_rect() -> Rect { Rect::from_xywh(611, 37, 38, 26) }
pub fn arrange_row_rect() -> Rect { Rect::from_xywh(652, 37, 36, 26) }
pub fn focus_sel_rect() -> Rect { Rect::from_xywh(691, 37, 44, 26) }
pub fn center_canvas_rect() -> Rect { Rect::from_xywh(738, 37, 46, 26) }

pub fn zoom_out_rect() -> Rect { Rect::from_xywh(790, 37, 22, 26) }
pub fn zoom_cycle_rect() -> Rect { Rect::from_xywh(814, 37, 38, 26) }
pub fn zoom_in_rect() -> Rect { Rect::from_xywh(854, 37, 20, 26) }

// ============================================================================
// Right Studio Inspector (`x = 668..880`, `y = 68..500`, inner `x = 676..872`)
// ============================================================================

pub fn card_scale_down_rect() -> Rect { Rect::from_xywh(676, 112, 62, 24) }
pub fn card_scale_reset_rect() -> Rect { Rect::from_xywh(741, 112, 64, 24) }
pub fn card_scale_up_rect() -> Rect { Rect::from_xywh(808, 112, 64, 24) }

pub fn card_flip_h_rect() -> Rect { Rect::from_xywh(676, 140, 62, 24) }
pub fn card_flip_v_rect() -> Rect { Rect::from_xywh(741, 140, 64, 24) }
pub fn card_gray_rect() -> Rect { Rect::from_xywh(808, 140, 64, 24) }

pub fn card_front_rect() -> Rect { Rect::from_xywh(676, 168, 62, 24) }
pub fn card_lock_rect() -> Rect { Rect::from_xywh(741, 168, 64, 24) }
pub fn card_delete_rect() -> Rect { Rect::from_xywh(808, 168, 64, 24) }

pub fn zoom_preset_rect(idx: usize) -> Rect {
    let i = idx.min(ZOOM_STEPS.len() - 1) as i32;
    Rect::from_xywh(676 + i * 39, 196, 37, 22)
}

pub fn note_input_rect() -> Rect { Rect::from_xywh(676, 246, 196, 26) }
pub fn sample_swatch_rect() -> Rect { Rect::from_xywh(676, 278, 24, 24) }
pub fn pin_color_rect() -> Rect { Rect::from_xywh(824, 278, 48, 24) }

pub fn reset_showcase_rect() -> Rect { Rect::from_xywh(814, 311, 58, 18) }

pub fn card_list_rect() -> Rect {
    Rect::from_xywh(676, 333, 196, (MAX_VISIBLE_CARD_LIST as i32) * 19 - 2)
}

pub fn card_list_item_rect(row: usize) -> Rect {
    Rect::from_xywh(676, 333 + (row as i32) * 19, 196, 17)
}

pub fn path_input_rect() -> Rect { Rect::from_xywh(676, 452, 196, 24) }

// ============================================================================
// Bottom 8-Color Board Palette Bar (`x = 0..880`, `y = 500..554`)
// ============================================================================

pub fn extract_palette_rect() -> Rect { Rect::from_xywh(8, 522, 64, 24) }
pub fn sort_palette_rect() -> Rect { Rect::from_xywh(76, 522, 50, 24) }

pub fn palette_slot_rect(idx: usize) -> Rect {
    let i = idx.min(PALETTE_SLOTS - 1) as i32;
    Rect::from_xywh(136 + i * 92, 507, 88, 40)
}

// ============================================================================
// Pure-Integer Camera / World <-> Screen Transforms
// ============================================================================

#[inline]
pub const fn viewport_center() -> (i32, i32) {
    (
        CANVAS_RECT.left + CANVAS_RECT.width() / 2,
        CANVAS_RECT.top + CANVAS_RECT.height() / 2,
    )
}

#[inline]
pub fn world_to_screen(wx: i32, wy: i32, cam_x: i32, cam_y: i32, zoom_pct: i32) -> (i32, i32) {
    let (vcx, vcy) = viewport_center();
    let sx = vcx + ((wx - cam_x) * zoom_pct) / 100;
    let sy = vcy + ((wy - cam_y) * zoom_pct) / 100;
    (sx, sy)
}

#[inline]
pub fn screen_to_world(sx: i32, sy: i32, cam_x: i32, cam_y: i32, zoom_pct: i32) -> (i32, i32) {
    let (vcx, vcy) = viewport_center();
    let z = zoom_pct.max(25);
    let wx = cam_x + ((sx - vcx) * 100) / z;
    let wy = cam_y + ((sy - vcy) * 100) / z;
    (wx, wy)
}

/// Scaled card header height on screen.
#[inline]
pub fn card_screen_header_h(zoom_pct: i32) -> i32 {
    ((CARD_HEADER_H * zoom_pct + 50) / 100).max(13)
}

/// Full screen-space rectangle of a reference card (header + body).
pub fn card_screen_rect(card: &RefCard, cam_x: i32, cam_y: i32, zoom_pct: i32) -> Rect {
    let (sx, sy) = world_to_screen(card.x, card.y, cam_x, cam_y, zoom_pct);
    let w = ((card.world_w() * zoom_pct + 50) / 100).max(28);
    let hh = card_screen_header_h(zoom_pct);
    let bh = ((card.world_body_h() * zoom_pct + 50) / 100).max(24);
    Rect::from_xywh(sx, sy, w, hh + bh)
}

/// Screen-space rectangle of a card's content body (below header strip).
pub fn card_body_screen_rect(card: &RefCard, cam_x: i32, cam_y: i32, zoom_pct: i32) -> Rect {
    let full = card_screen_rect(card, cam_x, cam_y, zoom_pct);
    let hh = card_screen_header_h(zoom_pct);
    Rect::new(full.left, (full.top + hh).min(full.bottom), full.right, full.bottom)
}

/// Bottom-right resize grip rectangle on screen for a selected unlocked card.
pub fn card_resize_handle_rect(card: &RefCard, cam_x: i32, cam_y: i32, zoom_pct: i32) -> Rect {
    let full = card_screen_rect(card, cam_x, cam_y, zoom_pct);
    Rect::from_xywh(full.right - 11, full.bottom - 11, 11, 11)
}

// ============================================================================
// Deterministic UI Hit-Testing
// ============================================================================

pub fn hit_ui(x: i32, y: i32, visible_card_rows: usize) -> Option<UiTarget> {
    // Top Toolbar
    if TOOLBAR_RECT.contains_point(x, y) {
        let btns: [(Rect, UiTarget); 20] = [
            (add_img_rect(), UiTarget::AddImage),
            (add_note_rect(), UiTarget::AddNote),
            (add_study_rect(), UiTarget::AddStudy),
            (save_rect(), UiTarget::SaveBoard),
            (load_rect(), UiTarget::LoadBoard),
            (export_png_rect(), UiTarget::ExportPng),
            (export_gpl_rect(), UiTarget::ExportGpl),
            (export_hex_rect(), UiTarget::ExportHex),
            (undo_rect(), UiTarget::Undo),
            (redo_rect(), UiTarget::Redo),
            (tool_select_rect(), UiTarget::ToolSelect),
            (tool_pick_rect(), UiTarget::ToolEyedropper),
            (global_gray_rect(), UiTarget::GlobalGrayscale),
            (arrange_grid_rect(), UiTarget::ArrangeGrid),
            (arrange_row_rect(), UiTarget::ArrangeRow),
            (focus_sel_rect(), UiTarget::FocusSelected),
            (center_canvas_rect(), UiTarget::CenterCanvas),
            (zoom_out_rect(), UiTarget::ZoomOut),
            (zoom_cycle_rect(), UiTarget::ZoomCycle),
            (zoom_in_rect(), UiTarget::ZoomIn),
        ];
        for (r, t) in btns {
            if r.contains_point(x, y) {
                return Some(t);
            }
        }
        return None;
    }

    // Right Inspector
    if INSPECTOR_RECT.contains_point(x, y) {
        let fixed: [(Rect, UiTarget); 13] = [
            (card_scale_down_rect(), UiTarget::CardScaleDown),
            (card_scale_reset_rect(), UiTarget::CardScaleReset),
            (card_scale_up_rect(), UiTarget::CardScaleUp),
            (card_flip_h_rect(), UiTarget::CardFlipH),
            (card_flip_v_rect(), UiTarget::CardFlipV),
            (card_gray_rect(), UiTarget::CardGrayscale),
            (card_front_rect(), UiTarget::CardBringFront),
            (card_lock_rect(), UiTarget::CardLock),
            (card_delete_rect(), UiTarget::CardDelete),
            (note_input_rect(), UiTarget::NoteInput),
            (pin_color_rect(), UiTarget::PinColor),
            (reset_showcase_rect(), UiTarget::ResetShowcase),
            (path_input_rect(), UiTarget::PathInput),
        ];
        for (r, t) in fixed {
            if r.contains_point(x, y) {
                return Some(t);
            }
        }
        for i in 0..ZOOM_STEPS.len() {
            if zoom_preset_rect(i).contains_point(x, y) {
                return Some(UiTarget::ZoomPreset(i));
            }
        }
        let rows = visible_card_rows.min(MAX_VISIBLE_CARD_LIST);
        for row in 0..rows {
            if card_list_item_rect(row).contains_point(x, y) {
                return Some(UiTarget::CardListItem(row));
            }
        }
        return None;
    }

    // Bottom Palette Bar
    if PALETTE_BAR_RECT.contains_point(x, y) {
        if extract_palette_rect().contains_point(x, y) {
            return Some(UiTarget::ExtractPalette);
        }
        if sort_palette_rect().contains_point(x, y) {
            return Some(UiTarget::SortPalette);
        }
        for i in 0..PALETTE_SLOTS {
            if palette_slot_rect(i).contains_point(x, y) {
                return Some(UiTarget::PaletteSlot(i));
            }
        }
        return None;
    }

    // Main Canvas
    if CANVAS_RECT.contains_point(x, y) {
        return Some(UiTarget::Canvas);
    }

    None
}
