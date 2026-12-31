//! InkStudio Pro — Deterministic pure-integer `880 x 580` at `(68, 46)` layout
//! shared identically by `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::model::{
    BrushKind, CANVAS_H, CANVAS_W, LAYER_COUNT, MAX_STABILIZER, PALETTE_SLOTS, PanelPreset,
};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const LEFT_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 176, 486);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(176, 68, 468, 486);
pub const RIGHT_RAIL_RECT: Rect = Rect::from_xywh(644, 68, WIN_W - 644, 486);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

/// Reserved non-overlapping rect in the window titlebar for `NID_APP_CTL` (`id = 1`).
pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H)
}

/// Non-overlapping header rect for the 4-layer stack (`Role::ScrollArea`, `NID_LAYERS_LIST`).
pub fn layers_list_rect() -> Rect {
    Rect::from_xywh(654, 166, 218, 16)
}

/// Centered 1:1 `400 x 320` illustration paper rect inside `VIEWPORT_RECT`.
pub const CANVAS_RECT: Rect = Rect::from_xywh(210, 152, CANVAS_W as i32, CANVAS_H as i32);
pub const TOP_RULER_RECT: Rect = Rect::from_xywh(210, 136, CANVAS_W as i32, 14);
pub const LEFT_RULER_RECT: Rect = Rect::from_xywh(192, 152, 16, CANVAS_H as i32);
pub const VIEWPORT_HUD_RECT: Rect = Rect::from_xywh(186, 76, 448, 28);
pub const VIEWPORT_FOOTER_RECT: Rect = Rect::from_xywh(186, 486, 448, 56);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    NewPage,
    SaveProj,
    LoadProj,
    ImportPng,
    ExportPng,
    ExportBmp,
    ExportPdf,
    Undo,
    Redo,
    FlipH,
    ClearLayer,
    ReloadDemo,
    SymOff,
    SymMirror,
    SymRadial,
    TonePattern,

    // Left Rail
    Brush(usize),
    SizeDec,
    SizeBar,
    SizeInc,
    OpacityDec,
    OpacityBar,
    OpacityInc,
    Stabilizer(u8),
    SwapColor,
    Swatch(usize),

    // Right Inspector
    PanelPreset(usize),
    LayerVis(usize),
    LayerSelect(usize),
    LayerBlend(usize),
    LayerOpacity(usize),
    PathInput,

    // Center Canvas
    Canvas,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn new_btn_rect() -> Rect { Rect::from_xywh(8, 37, 40, 26) }
pub fn save_btn_rect() -> Rect { Rect::from_xywh(52, 37, 44, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(100, 37, 44, 26) }
pub fn import_png_rect() -> Rect { Rect::from_xywh(148, 37, 58, 26) }

pub fn export_png_rect() -> Rect { Rect::from_xywh(217, 37, 44, 26) }
pub fn export_bmp_rect() -> Rect { Rect::from_xywh(265, 37, 44, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(313, 37, 46, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(370, 37, 48, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(422, 37, 48, 26) }

pub fn flip_h_rect() -> Rect { Rect::from_xywh(481, 37, 52, 26) }
pub fn clear_layer_rect() -> Rect { Rect::from_xywh(537, 37, 48, 26) }
pub fn reload_demo_rect() -> Rect { Rect::from_xywh(589, 37, 52, 26) }

pub fn sym_off_rect() -> Rect { Rect::from_xywh(652, 37, 38, 26) }
pub fn sym_mirror_rect() -> Rect { Rect::from_xywh(694, 37, 52, 26) }
pub fn sym_radial_rect() -> Rect { Rect::from_xywh(750, 37, 44, 26) }
pub fn tone_pattern_rect() -> Rect { Rect::from_xywh(800, 37, 72, 26) }

// ============================================================================
// Left Studio Rail (`x = 0..176`, `y = 68..554`)
// ============================================================================

pub fn brush_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(8 + col * 82, 92 + row * 30, 78, 26)
}

pub fn size_dec_rect() -> Rect { Rect::from_xywh(8, 208, 28, 24) }
pub fn size_bar_rect() -> Rect { Rect::from_xywh(40, 208, 96, 24) }
pub fn size_inc_rect() -> Rect { Rect::from_xywh(140, 208, 28, 24) }

pub fn opacity_dec_rect() -> Rect { Rect::from_xywh(8, 258, 28, 24) }
pub fn opacity_bar_rect() -> Rect { Rect::from_xywh(40, 258, 96, 24) }
pub fn opacity_inc_rect() -> Rect { Rect::from_xywh(140, 258, 28, 24) }

pub fn stabilizer_rect(level: u8) -> Rect {
    Rect::from_xywh(8 + (level as i32) * 27, 308, 24, 24)
}

pub fn fg_chip_rect() -> Rect { Rect::from_xywh(8, 350, 36, 28) }
pub fn bg_chip_rect() -> Rect { Rect::from_xywh(48, 356, 22, 22) }
pub fn swap_color_rect() -> Rect { Rect::from_xywh(122, 352, 46, 26) }

pub fn swatch_rect(idx: usize) -> Rect {
    let col = (idx % 4) as i32;
    let row = (idx / 4) as i32;
    Rect::from_xywh(8 + col * 41, 406 + row * 34, 37, 30)
}

// ============================================================================
// Right Studio Inspector (`x = 644..880`, `y = 68..554`)
// ============================================================================

pub fn panel_preset_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(654 + col * 112, 92 + row * 32, 106, 26)
}

/// Visual slot index (`0` = top Layer 3 Ink Lineart, `3` = bottom Layer 0 Paper/BG).
#[inline]
pub const fn layer_to_slot(layer_idx: usize) -> usize {
    (LAYER_COUNT - 1).saturating_sub(layer_idx)
}

pub fn layer_card_rect(layer_idx: usize) -> Rect {
    let slot = layer_to_slot(layer_idx) as i32;
    Rect::from_xywh(654, 186 + slot * 68, 218, 62)
}

pub fn layer_vis_rect(layer_idx: usize) -> Rect {
    let card = layer_card_rect(layer_idx);
    Rect::from_xywh(card.left + 6, card.top + 6, 26, 24)
}

pub fn layer_select_rect(layer_idx: usize) -> Rect {
    let card = layer_card_rect(layer_idx);
    Rect::from_xywh(card.left + 36, card.top + 6, 176, 24)
}

pub fn layer_blend_rect(layer_idx: usize) -> Rect {
    let card = layer_card_rect(layer_idx);
    Rect::from_xywh(card.left + 6, card.top + 34, 104, 22)
}

pub fn layer_opacity_rect(layer_idx: usize) -> Rect {
    let card = layer_card_rect(layer_idx);
    Rect::from_xywh(card.left + 116, card.top + 34, 96, 22)
}

pub fn path_input_rect() -> Rect {
    Rect::from_xywh(654, 486, 218, 26)
}

// ============================================================================
// Coordinate Mapping & Unified Hit-Testing
// ============================================================================

/// Map window pixel `(x, y)` inside `CANVAS_RECT` to exact canvas coordinate `(0..400, 0..320)`.
#[inline]
pub fn screen_to_canvas(x: i32, y: i32) -> Option<(i32, i32)> {
    if CANVAS_RECT.contains_point(x, y) {
        Some((x - CANVAS_RECT.left, y - CANVAS_RECT.top))
    } else {
        None
    }
}

/// Clamp window pixel `(x, y)` during active stroke dragging into canvas bounds.
#[inline]
pub fn screen_to_canvas_clamped(x: i32, y: i32) -> (i32, i32) {
    let cx = (x - CANVAS_RECT.left).clamp(0, CANVAS_W as i32 - 1);
    let cy = (y - CANVAS_RECT.top).clamp(0, CANVAS_H as i32 - 1);
    (cx, cy)
}

/// Map bar click `x` inside `size_bar_rect()` to brush size `1..=24`.
pub fn size_from_bar_x(x: i32) -> u8 {
    let r = size_bar_rect();
    let rel = (x - r.left).clamp(0, r.width() - 1);
    let v = 1 + (rel * 23 + (r.width() - 1) / 2) / (r.width() - 1).max(1);
    v.clamp(1, 24) as u8
}

/// Map bar click `x` inside `opacity_bar_rect()` to brush opacity `15..=100`.
pub fn opacity_from_bar_x(x: i32) -> u8 {
    let r = opacity_bar_rect();
    let rel = (x - r.left).clamp(0, r.width() - 1);
    let v = 15 + (rel * 85 + (r.width() - 1) / 2) / (r.width() - 1).max(1);
    v.clamp(15, 100) as u8
}

pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    // 1. Top Toolbar
    if TOOLBAR_RECT.contains_point(x, y) {
        let btns = [
            (new_btn_rect(), UiTarget::NewPage),
            (save_btn_rect(), UiTarget::SaveProj),
            (load_btn_rect(), UiTarget::LoadProj),
            (import_png_rect(), UiTarget::ImportPng),
            (export_png_rect(), UiTarget::ExportPng),
            (export_bmp_rect(), UiTarget::ExportBmp),
            (export_pdf_rect(), UiTarget::ExportPdf),
            (undo_rect(), UiTarget::Undo),
            (redo_rect(), UiTarget::Redo),
            (flip_h_rect(), UiTarget::FlipH),
            (clear_layer_rect(), UiTarget::ClearLayer),
            (reload_demo_rect(), UiTarget::ReloadDemo),
            (sym_off_rect(), UiTarget::SymOff),
            (sym_mirror_rect(), UiTarget::SymMirror),
            (sym_radial_rect(), UiTarget::SymRadial),
            (tone_pattern_rect(), UiTarget::TonePattern),
        ];
        for (r, t) in btns {
            if r.contains_point(x, y) {
                return Some(t);
            }
        }
        return None;
    }

    // 2. Left Rail
    if LEFT_RAIL_RECT.contains_point(x, y) {
        for i in 0..BrushKind::ALL.len() {
            if brush_rect(i).contains_point(x, y) {
                return Some(UiTarget::Brush(i));
            }
        }
        if size_dec_rect().contains_point(x, y) {
            return Some(UiTarget::SizeDec);
        }
        if size_bar_rect().contains_point(x, y) {
            return Some(UiTarget::SizeBar);
        }
        if size_inc_rect().contains_point(x, y) {
            return Some(UiTarget::SizeInc);
        }
        if opacity_dec_rect().contains_point(x, y) {
            return Some(UiTarget::OpacityDec);
        }
        if opacity_bar_rect().contains_point(x, y) {
            return Some(UiTarget::OpacityBar);
        }
        if opacity_inc_rect().contains_point(x, y) {
            return Some(UiTarget::OpacityInc);
        }
        for lv in 0..=MAX_STABILIZER {
            if stabilizer_rect(lv).contains_point(x, y) {
                return Some(UiTarget::Stabilizer(lv));
            }
        }
        if swap_color_rect().contains_point(x, y) || bg_chip_rect().contains_point(x, y) {
            return Some(UiTarget::SwapColor);
        }
        for i in 0..PALETTE_SLOTS {
            if swatch_rect(i).contains_point(x, y) {
                return Some(UiTarget::Swatch(i));
            }
        }
        return None;
    }

    // 3. Right Inspector
    if RIGHT_RAIL_RECT.contains_point(x, y) {
        for i in 0..PanelPreset::ALL.len() {
            if panel_preset_rect(i).contains_point(x, y) {
                return Some(UiTarget::PanelPreset(i));
            }
        }
        for li in 0..LAYER_COUNT {
            if layer_vis_rect(li).contains_point(x, y) {
                return Some(UiTarget::LayerVis(li));
            }
            if layer_select_rect(li).contains_point(x, y) {
                return Some(UiTarget::LayerSelect(li));
            }
            if layer_blend_rect(li).contains_point(x, y) {
                return Some(UiTarget::LayerBlend(li));
            }
            if layer_opacity_rect(li).contains_point(x, y) {
                return Some(UiTarget::LayerOpacity(li));
            }
        }
        if path_input_rect().contains_point(x, y) {
            return Some(UiTarget::PathInput);
        }
        return None;
    }

    // 4. Center Canvas
    if CANVAS_RECT.contains_point(x, y) {
        return Some(UiTarget::Canvas);
    }

    None
}
